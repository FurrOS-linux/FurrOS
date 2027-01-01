//! Long-running jobs run outside Qt's event loop. Device handles and verified
//! hashes stay here. A view can only select a row from the latest scan.
#[path = "controller/conditions.rs"]
mod conditions;
#[path = "controller/guide.rs"]
mod guide;
#[path = "controller/live.rs"]
mod live;
#[path = "controller/updates.rs"]
pub(crate) mod updates;
use anyhow::{bail, ensure, Context, Result};
use furros_downloader::boot::power::Action;
#[cfg(not(windows))]
use furros_downloader::usb;
#[cfg(windows)]
use furros_downloader::winusb as usb;
use furros_downloader::{inspect_saved, Build, Http, Transfer};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Deserialize, Debug)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Request {
    Find,
    Inspect {
        index: usize,
        folder: PathBuf,
        serial: u64,
    },
    Start {
        index: usize,
        folder: PathBuf,
        local: Option<PathBuf>,
    },
    Cancel,
    Poll,
    Disks,
    Write {
        serial: u64,
        index: usize,
        confirmed: bool,
        lang: String,
    },
    Conditions {
        lang: String,
        size: Option<u64>,
    },
    CheckUpdate,
    ApplyUpdate {
        version: String,
        confirmed: bool,
    },
    Repair {
        confirmed: bool,
        lang: String,
    },
    BootGuide {
        lang: String,
    },
    Live {
        restart: bool,
        confirmed: bool,
        lang: String,
    },
    Power {
        action: Action,
        elevated: bool,
        read: bool,
        confirmed: bool,
    },
    Close,
}

#[derive(Clone, PartialEq, Eq)]
struct Image {
    path: PathBuf,
    digest: String,
    size: u64,
}

enum Finished {
    Release(Vec<Build>),
    Local(Image),
    Disks(Vec<usb::Disk>),
    Written,
    Live(&'static str),
    Guide(Value),
    Power(Action, &'static str),
    Message(Value),
}

enum Event {
    Info(Value),
    Done(&'static str, Result<Finished>),
    Scan(u64, Result<Value>),
    Conditions(Value),
    Updates(Result<Option<furros_downloader::update::Update>>),
    #[cfg(any(windows, test))]
    Repaired(u32),
    Offer(Image, bool),
}

struct Thread {
    cancel: Arc<AtomicBool>,
    worker: JoinHandle<()>,
}
impl Thread {
    fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    fn join(self) {
        let _ = self.worker.join();
    }
}

pub struct Controller {
    opts: super::Args,
    http: Arc<Http>,
    builds: Vec<Build>,
    image: Option<Image>,
    devices: Vec<usb::Disk>,
    serial: u64,
    task: Option<Thread>,
    probe: Option<JoinHandle<()>>,
    live_scan: Option<JoinHandle<()>>,
    repair_job: Option<JoinHandle<()>>,
    updates: updates::Updates,
    access: live::Access,
    scans: Vec<Thread>,
    active_scan: u64,
    pending: Option<(usize, PathBuf, u64)>,
    writing: bool,
    guide: guide::Guide,
    closing: bool,
    send: Sender<Event>,
    events: Receiver<Event>,
}

fn describe(b: &Build) -> Value {
    json!({"title":b.title,"tag":b.tag,"name":b.iso_name,"size":b.size,"parts":b.pieces.len(),
        "offline":b.offline,"base":b.base})
}

fn reporter(tx: &Sender<Event>) -> impl FnMut(&'static str, u64, u64) + '_ {
    let mut previous = "";
    let mut last = Instant::now();
    let mut bytes = 0;
    move |stage, done, total| {
        let elapsed = last.elapsed().as_secs_f64();
        let same = previous == stage && done >= bytes;
        if same && done < total && elapsed < 0.08 {
            return;
        }
        let rate = if same && elapsed >= 0.02 {
            ((done - bytes) as f64 / elapsed) as u64
        } else {
            0
        };
        let _ = tx.send(Event::Info(
            json!({"event":"progress","stage":stage,"done":done,"total":total,"speed":rate}),
        ));
        last = Instant::now();
        previous = stage;
        bytes = done;
    }
}

fn protected<T>(job: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(job))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("Could not finish the operation")))
}

impl Controller {
    pub fn new(opts: super::Args, http: Http) -> Self {
        let (send, events) = mpsc::channel();
        Self {
            opts,
            http: Arc::new(http),
            builds: vec![],
            devices: vec![],
            image: None,
            serial: 0,
            task: None,
            probe: None,
            live_scan: None,
            repair_job: None,
            updates: Default::default(),
            access: Default::default(),
            scans: vec![],
            active_scan: 0,
            pending: None,
            writing: false,
            guide: Default::default(),
            closing: false,
            send,
            events,
        }
    }
    fn start<F>(&mut self, operation: &'static str, job: F) -> Result<Value>
    where
        F: FnOnce(&Sender<Event>, &AtomicBool) -> Result<Finished> + Send + 'static,
    {
        ensure!(self.task.is_none(), "A job is already running");
        self.cancel_scans();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let send = self.send.clone();
        let worker = thread::Builder::new()
            .name(operation.into())
            .spawn(move || {
                let result = protected(|| job(&send, &stop));
                let _ = send.send(Event::Done(operation, result));
            })?;
        self.task = Some(Thread { cancel, worker });
        self.writing = matches!(operation, "write" | "power" | "live" | "upgrade");
        Ok(json!({"event":"started","task":operation}))
    }
    fn cancel_scans(&mut self) {
        for scan in &self.scans {
            scan.stop();
        }
        self.active_scan = 0;
        self.pending = None;
    }
    fn inspect(&mut self, index: usize, folder: PathBuf, serial: u64) -> Result<Value> {
        self.cancel_scans();
        let b = self.builds.get(index).context("Unknown edition")?.clone();
        ensure!(serial > 0, "Invalid saved-file request");
        self.active_scan = serial;
        self.scans.retain(|scan| !scan.worker.is_finished());
        if self.scans.len() >= 2 {
            self.pending = Some((index, folder, serial));
            return Ok(Value::Null);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let send = self.send.clone();
        let http = self.http.clone();
        let expected = self.opts.sha256.clone();
        let worker=thread::Builder::new().name("saved".into()).spawn(move||{
            let result=protected(||{
                let want=http.expected_hash(&b,expected.as_deref())?;
                let s=inspect_saved(&b,&folder,&want,&stop)?;
                Ok(json!({"event":"saved","serial":serial,"iso":s.iso,"verified":s.verified,"pending":s.pending}))
            });
            let _=send.send(Event::Scan(serial,result));
        })?;
        self.scans.push(Thread { cancel, worker });
        Ok(Value::Null)
    }
    fn find(&mut self) -> Result<Value> {
        self.builds.clear();
        self.image = None;
        self.devices.clear();
        if self.opts.demo {
            return Ok(
                json!({"event":"found","builds":[{"title":"FurrOS 1.0","tag":"demo","name":"FurrOS-1.0-x86_64.iso",
                   "size":2718859264u64,"parts":2,"offline":false,"base":"arch"}]}),
            );
        }
        #[cfg(feature = "local-offline")]
        {
            self.start("release", |_, _| {
                Ok(Finished::Release(furros_downloader::local_image::editions()?))
            })
        }
        #[cfg(all(feature = "beta-pair", not(feature = "local-offline")))]
        {
            self.start("release", |_, _| {
                let channel = furros_downloader::channel::bundled()?;
                Ok(Finished::Release(channel.preview()?))
            })
        }
        #[cfg(not(any(feature = "local-offline", feature = "beta-pair")))]
        {
            let http = self.http.clone();
            #[cfg(not(feature = "bundled"))]
            let (repo, tag) = (self.opts.repo.clone(), self.opts.tag.clone());
            let hash = self.opts.sha256.is_some();
            self.start("release", move |_, _| {
                #[cfg(feature = "bundled")]
                let mut builds = furros_downloader::channel::bundled()?.find(&http)?;
                #[cfg(not(feature = "bundled"))]
                let mut builds = http.editions(&repo, tag.as_deref())?;
                if hash {
                    builds.truncate(1);
                }
                ensure!(!builds.is_empty(), "No usable ISO in this release");
                Ok(Finished::Release(builds))
            })
        }
    }
    fn transfer(&mut self, index: usize, folder: PathBuf, local: Option<PathBuf>) -> Result<Value> {
        self.image = None;
        self.devices.clear();
        if self.opts.demo {
            return self.start("download",move|send,stop|{
                let mut progress=reporter(send);
                let size=2_718_859_264u64;
                for (stage,steps,wait) in [("download",100,110),("join",50,50),("check",25,50)]{
                    for i in 0..=steps{
                        ensure!(!stop.load(Ordering::Relaxed),"Stopped");
                        progress(stage,size*i/steps,size);
                        thread::sleep(Duration::from_millis(wait));
                    }
                }
                Ok(Finished::Message(json!({"event":"done","path":folder.join("FurrOS-1.0-x86_64.iso"),"verified":false})))
            });
        }
        let b = self.builds.get(index).context("Unknown edition")?.clone();
        let http = self.http.clone();
        #[cfg(feature = "local-offline")]
        ensure!(local.is_some(), "Choose the ISO from this kit");
        let expected = self.opts.sha256.clone();
        self.start("download", move |send, stop| {
            #[cfg(all(feature = "beta-pair", not(feature = "local-offline")))]
            let b = if local.is_none() {
                ensure!(!stop.load(Ordering::Relaxed), "Stopped");
                let published = furros_downloader::channel::bundled()?.find(&http)?;
                ensure!(!stop.load(Ordering::Relaxed), "Stopped");
                published.into_iter().find(|online| {
                    online.tag == b.tag && online.iso_name == b.iso_name && online.size == b.size
                }).context("The selected edition is not published")?
            } else {
                b
            };
            let digest = http.expected_hash(&b, expected.as_deref())?;
            let transfer = Transfer { http: &http, stop };
            let mut progress = reporter(send);
            let path = if let Some(local) = local {
                transfer.verify(&b, &local, &digest, |e| progress(e.stage, e.done, e.total))?
            } else {
                transfer.run(&b, &folder, &digest, false, &mut progress)?
            };
            Ok(Finished::Local(Image {
                path,
                digest,
                size: b.size,
            }))
        })
    }

    fn disks(&mut self) -> Result<Value> {
        self.devices.clear();
        self.serial = self.serial.checked_add(1).context("Rescan limit reached")?;
        if self.opts.demo {
            return Ok(json!({"event":"disks","serial":self.serial,"devices":[]}));
        }
        ensure!(
            self.image.is_some(),
            "Verify an image before choosing a USB device"
        );
        self.start("disks", |_, _| Ok(Finished::Disks(usb::disks()?)))
    }

    fn write(&mut self, serial: u64, index: usize, confirmed: bool, lang: String) -> Result<Value> {
        ensure!(!self.opts.demo, "Demo mode");
        ensure!(confirmed, "Confirmation required");
        ensure!(
            matches!(lang.as_str(), "ru" | "en" | "es" | "de" | "pl"),
            "Invalid language"
        );
        ensure!(
            serial != 0 && serial == self.serial,
            "Please select the USB drive again"
        );
        let disk = self.devices.get(index).context("Unknown device")?.clone();
        let image = self.image.clone().context("No verified image")?;
        disk.check(image.size)?;
        self.devices.clear();
        self.start("write", move |send, stop| {
            #[cfg(windows)]
            {
                ensure!(!stop.load(Ordering::Relaxed), "Stopped");
                usb::write_desktop(&image.path, &disk, &image.digest, &lang, reporter(send))?;
            }
            #[cfg(not(windows))]
            usb::write_with(
                usb::Prompt::Desktop,
                &image.path,
                &disk,
                &image.digest,
                stop,
                reporter(send),
            )?;
            Ok(Finished::Written)
        })
    }

    fn repair(&mut self, confirmed: bool, lang: String) -> Result<Value> {
        ensure!(
            confirmed && !self.opts.demo && cfg!(windows),
            "Repair unavailable"
        );
        ensure!(
            matches!(lang.as_str(), "en" | "ru" | "es" | "de" | "pl"),
            "Invalid language"
        );
        ensure!(
            !self.closing
                && self.repair_job.is_none()
                && self
                    .task
                    .as_ref()
                    .is_none_or(|t| t.worker.thread().name() == Some("release")),
            "A job is already running"
        );
        #[cfg(not(windows))]
        bail!("Windows only");
        #[cfg(windows)]
        self.run_repair(move || furros_downloader::repair::launch(&lang))
    }
    #[cfg(any(windows, test))]
    fn run_repair(&mut self, job: impl FnOnce() -> u32 + Send + 'static) -> Result<Value> {
        let send = self.send.clone();
        self.repair_job = Some(
            thread::Builder::new()
                .name("repair".into())
                .spawn(move || {
                    let code =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).unwrap_or(1);
                    let _ = send.send(Event::Repaired(code));
                })?,
        );
        Ok(json!({"event":"started","task":"repair"}))
    }
    fn poll(&mut self) -> Result<Value> {
        self.scans.retain(|scan| !scan.worker.is_finished());
        if self.scans.len() < 2 {
            if let Some((index, folder, serial)) = self.pending.take() {
                self.inspect(index, folder, serial)?;
            }
        }
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Info(p) => {
                    if !self.closing {
                        return Ok(p);
                    }
                }
                Event::Offer(image, offered) => {
                    if let Some(event) = self.live_result(&image, offered) {
                        return Ok(event);
                    }
                }
                #[cfg(any(windows, test))]
                Event::Repaired(code) => {
                    if let Some(worker) = self.repair_job.take() {
                        let _ = worker.join();
                    }
                    return Ok(json!({"event":"repair","code":code}));
                }
                Event::Updates(result) => {
                    let event = self.updates.complete(result);
                    if !self.closing {
                        return Ok(event);
                    }
                }
                Event::Conditions(v) => {
                    if let Some(worker) = self.probe.take() {
                        let _ = worker.join();
                    }
                    if !self.closing {
                        return Ok(v);
                    }
                }
                Event::Scan(serial, result) => {
                    if self.closing || self.active_scan != serial || self.task.is_some() {
                        continue;
                    }
                    self.active_scan = 0;
                    return Ok(result.unwrap_or_else(
                        |_| json!({"event":"saved","serial":serial,"unavailable":true}),
                    ));
                }
                Event::Done(task, result) => {
                    self.writing = false;
                    let cancelled = if let Some(active) = self.task.take() {
                        let flag = active.cancel.load(Ordering::Relaxed);
                        active.join();
                        flag
                    } else {
                        false
                    };
                    if self.closing {
                        continue;
                    }
                    if cancelled && result.is_err() {
                        return Ok(json!({"event":"paused"}));
                    }
                    return Ok(match result {
                        Err(e) => failure(task, &e),
                        Ok(Finished::Release(builds)) => {
                            self.builds = builds;
                            json!({"event":"found","builds":self.builds.iter().map(describe).collect::<Vec<_>>()})
                        }
                        Ok(Finished::Local(image)) => {
                            let p = json!({"event":"done","path":image.path,"sha256":image.digest,"verified":true});
                            self.live_offer(&image);
                            self.image = Some(image);
                            p
                        }
                        Ok(Finished::Disks(disks)) => {
                            self.devices = disks;
                            let devices=self.devices.iter().map(|d|
                                json!({"model":d.model,"path":d.path,"size":d.size,"sector":d.logical})
                            ).collect::<Vec<_>>();
                            json!({"event":"disks","serial":self.serial,"devices":devices})
                        }
                        Ok(Finished::Live(outcome)) => self.access.finish(outcome),
                        Ok(Finished::Written) => {
                            self.access = Default::default();
                            self.guide = guide::Guide {
                                written: true,
                                ..Default::default()
                            };
                            json!({"event":"written"})
                        }
                        Ok(Finished::Guide(payload)) => {
                            self.guide.mode = payload["mode"].as_str().map(String::from);
                            payload
                        }
                        Ok(Finished::Power(action, result)) => self.guide.complete(action, result),
                        Ok(Finished::Message(p)) => p,
                    });
                }
            }
        }
        if self.closing
            && self.task.is_none()
            && self.updates.job.is_none()
            && self.probe.is_none()
            && self.live_scan.is_none()
            && self.scans.is_empty()
        {
            return Ok(json!({"event":"closed"}));
        }
        Ok(Value::Null)
    }

    fn call(&mut self, op: Request) -> Result<Value> {
        match op {
            Request::Poll => self.poll(),
            Request::Close => {
                if self.writing || self.repair_job.is_some() {
                    return Ok(json!({"event":"busy"}));
                }
                self.closing = true;
                if let Some(worker) = &self.updates.job {
                    worker.stop();
                }
                self.cancel_scans();
                if let Some(task) = &self.task {
                    task.stop();
                }
                self.poll()
            }
            Request::Cancel => {
                if !self.writing {
                    if let Some(task) = &self.task {
                        task.stop();
                    }
                }
                Ok(Value::Null)
            }
            Request::Repair { confirmed, lang } => self.repair(confirmed, lang),
            Request::Conditions { lang, size } => self.conditions(lang, size),
            _ if self.repair_job.is_some() && !matches!(op, Request::Inspect { .. }) => {
                bail!("Repair is in progress")
            }
            _ if self.closing || self.task.is_some() => bail!("A job is already running"),
            Request::CheckUpdate => self.check_update(),
            Request::ApplyUpdate { version, confirmed } => self.apply_update(&version, confirmed),
            Request::Live {
                restart,
                confirmed,
                lang,
            } => self.live(restart, confirmed, lang),
            Request::BootGuide { lang } => self.boot_guide(lang),
            Request::Power {
                action,
                elevated,
                read,
                confirmed,
            } => self.power(action, elevated, read, confirmed),
            Request::Find => {
                self.guide = Default::default();
                self.access = Default::default();
                self.find()
            }
            Request::Inspect {
                index,
                folder,
                serial,
            } => {
                if self.opts.demo {
                    return Ok(json!({"event":"saved","serial":serial}));
                }
                self.inspect(index, folder, serial)
            }
            Request::Start {
                index,
                folder,
                local,
            } => {
                self.guide = Default::default();
                self.access = Default::default();
                self.transfer(index, folder, local)
            }
            Request::Disks => self.disks(),
            Request::Write {
                serial,
                index,
                confirmed,
                lang,
            } => self.write(serial, index, confirmed, lang),
        }
    }

    pub fn request(&mut self, input: &[u8]) -> Value {
        protected(|| self.call(serde_json::from_slice(input)?))
            .unwrap_or_else(|e| failure("request", &e))
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        self.cancel_scans();
        if let Some(task) = self.task.take() {
            if !self.writing {
                task.stop();
            }
            task.join();
        }
        if let Some(worker) = self.updates.job.take() {
            worker.stop();
            worker.join();
        }
        if let Some(worker) = self.probe.take() {
            let _ = worker.join();
        }
        if let Some(worker) = self.live_scan.take() {
            let _ = worker.join();
        }
        if let Some(worker) = self.repair_job.take() {
            let _ = worker.join();
        }
        for scan in self.scans.drain(..) {
            scan.join();
        }
    }
}

fn failure(task: &str, e: &anyhow::Error) -> Value {
    let msg = e.to_string();
    let message = msg
        .split_whitespace()
        .map(|w| if w.contains("://") { "…" } else { w })
        .collect::<Vec<_>>()
        .join(" ");
    json!({"event":"error","task":task,"message":message})
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use sha2::{Digest, Sha256};
    use std::fs;

    const BODY: &[u8] = &[25; 2048];
    #[test]
    fn repair_must_not_race_writes_and_never_uses_uac_in_demo() {
        let mut c = client();
        let request = |confirmed| Request::Repair {
            confirmed,
            lang: "en".to_string(),
        };
        assert!(c.call(request(false)).is_err());
        c.opts.demo = true;
        assert!(c.call(request(true)).is_err());
        assert_eq!(c.run_repair(|| 10).unwrap()["task"], "repair");
        assert_eq!(c.call(Request::Close).unwrap()["event"], "busy");
        assert!(c.call(Request::Disks).is_err());
        assert!(c.call(request(true)).is_err());
        assert_eq!(receive(&mut c), json!({"event":"repair","code":10}));
        assert_eq!(c.call(Request::Close).unwrap()["event"], "closed");
    }
    #[test]
    fn release_lookup_and_repair_are_independent() {
        let mut c = client();
        c.start("release", |_, _| {
            Ok(Finished::Message(json!({"event":"found"})))
        })
        .unwrap();
        c.run_repair(|| 11).unwrap();
        let mut values = vec![receive(&mut c), receive(&mut c)];
        values.sort_by_key(|v| v["event"].as_str().unwrap().to_string());
        assert_eq!(
            values,
            vec![
                json!({"event":"found"}),
                json!({"event":"repair","code":11})
            ]
        );
        assert!(c.repair_job.is_none());
    }
    fn client() -> Controller {
        let args = super::super::Args::try_parse_from(["furros-downloader"]).unwrap();
        let http = Http::new(None).unwrap();
        let mut c = Controller::new(args, http);
        let release=serde_json::from_value(json!({"tag_name":"v1","name":"FurrOS","assets":[{
            "name":"furros.iso","size":BODY.len(),"browser_download_url":"https://github.com/FurrOS-linux/FurrOS/releases/download/v1/furros.iso",
            "digest":format!("sha256:{:x}",Sha256::digest(BODY))
        }]})).unwrap();
        c.builds.push(Build::from_release(&release, false).unwrap());
        c
    }
    fn receive(c: &mut Controller) -> Value {
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            let value = c.call(Request::Poll).unwrap();
            if !value.is_null() && value["event"] != "progress" {
                return value;
            }
            assert!(
                Instant::now() < until,
                "timed out waiting for a terminal event"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    #[cfg(feature = "beta-pair")]
    fn both_live_editions_are_available_before_contacting_the_release_server() {
        let mut c = client();
        c.call(Request::Find).unwrap();
        assert_eq!(receive(&mut c)["event"], "found");
        assert_eq!(c.builds.len(), 2);
        assert!(!c.builds[0].offline && c.builds[1].offline);
        for b in &c.builds {
            assert_eq!(b.tag, "v1.0-beta5");
            let hash = c.http.expected_hash(b, None).unwrap();
            furros_downloader::local_image::check_identity(&hash, b.size).unwrap();
            assert!(b.pieces.iter().all(|asset| asset.browser_download_url.is_empty()));
            let dir = tempfile::tempdir().unwrap();
            inspect_saved(b, dir.path(), &hash, &AtomicBool::new(false)).unwrap();
        }
        #[cfg(feature = "local-offline")]
        assert!(c.transfer(0, PathBuf::new(), None).is_err());
    }
    #[test]
    fn only_a_verified_local_image_can_be_offered_to_the_writer() {
        let mut c = client();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("копия.iso");
        fs::write(&path, BODY).unwrap();
        let request = json!({"op":"start","index":0,"local":path,"folder":dir.path()}).to_string();
        assert_eq!(c.request(request.as_bytes())["event"], "started");
        assert_eq!(c.request(request.as_bytes())["event"], "error");
        let done = receive(&mut c);
        assert_eq!(done["event"], "done");
        assert_eq!(done["verified"], true);
        assert!(c.image.is_some());
        fs::write(&path, [0u8; BODY.len()]).unwrap();
        c.request(request.as_bytes());
        assert_eq!(receive(&mut c)["event"], "error");
        assert!(c.image.is_none());
        assert!(c.disks().is_err());
    }
    #[test]
    fn rejects_stale_rows_unconfirmed_selection_and_invalid_operations() {
        let mut c = client();
        c.serial = 4;
        for (serial, confirmed) in [(0, true), (3, true), (4, false), (4, true)] {
            let req =
                json!({"op":"write","serial":serial,"index":0,"confirmed":confirmed,"lang":"en"});
            assert_eq!(c.request(req.to_string().as_bytes())["event"], "error");
            assert!(c.task.is_none());
        }
        assert_eq!(c.request(b"{}")["event"], "error");
        assert_eq!(c.request(br#"{"op":"write","index":0}"#)["event"], "error");
        assert_eq!(c.request(&[0xff])["event"], "error");
        assert!(!failure(
            "download",
            &anyhow::anyhow!("Refused https://example.invalid/x?p=1")
        )["message"]
            .to_string()
            .contains("example.invalid"));
    }
    #[test]
    fn rapid_folder_changes_only_apply_the_last_scan() {
        let mut c = client();
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("furros.iso"), BODY).unwrap();
        for serial in 1..=25 {
            let folder = if serial < 25 {
                dir.path().join("unknown")
            } else {
                dir.path().to_path_buf()
            };
            c.inspect(0, folder, serial).unwrap();
            assert!(c.scans.len() <= 2);
        }
        let saved = receive(&mut c);
        assert_eq!(saved["serial"], 25);
        assert_eq!(saved["iso"], true);
        assert!(c.poll().unwrap().is_null());
    }
    #[test]
    fn demo_pause_and_close_never_publish_a_real_image() {
        let mut c = client();
        c.opts.demo = true;
        c.transfer(0, PathBuf::new(), None).unwrap();
        c.call(Request::Cancel).unwrap();
        assert_eq!(receive(&mut c)["event"], "paused");
        assert!(c.image.is_none());
        c.transfer(0, PathBuf::new(), None).unwrap();
        let event = c.call(Request::Close).unwrap();
        if event["event"] != "closed" {
            assert_eq!(receive(&mut c)["event"], "closed");
        }
        assert!(c.image.is_none());
        assert!(c.task.is_none());
        assert!(c.call(Request::Find).is_err());
    }
    #[test]
    fn changed_image_and_demo_cannot_authorize_live() {
        let mut c = client();
        c.opts.demo = true;
        let old = Image {
            digest: "a".repeat(64),
            path: "first.iso".into(),
            size: 555,
        };
        let now = Image {
            digest: "b".repeat(64),
            path: "second.iso".into(),
            size: 666,
        };
        c.image = Some(now.clone());
        assert!(c.live_result(&old, true).is_none());
        assert_eq!(c.access, live::Access::Unavailable);
        c.access = live::Access::Prepared;
        assert!(c.live(true, true, "en".into()).is_err());
        let _ = c.call(Request::Find);
        assert_eq!(c.access, live::Access::Unavailable);
        assert!(c.live(true, true, "en".into()).is_err());
        assert!(!c.writing);
    }
    #[test]
    fn read_only_checks_can_repeat_before_a_build_is_known() {
        let mut c = client();
        c.opts.demo = true;
        c.conditions("de".into(), None).unwrap();
        assert!(c.conditions("de".into(), Some(25)).is_err());
        let reply = receive(&mut c);
        assert_eq!(reply["event"], "conditions");
        assert_eq!(reply["status"], "unknown");
        c.conditions("es".into(), Some(2048)).unwrap();
        let next = receive(&mut c);
        if cfg!(debug_assertions) {
            assert_eq!(next["status"], "pass");
        }
        assert!(c.probe.is_none() && c.task.is_none());
        c.conditions("ru".into(), None).unwrap();
        let r = c.call(Request::Close).unwrap();
        if r["event"] != "closed" {
            assert_eq!(receive(&mut c)["event"], "closed");
        }
        assert!(c.probe.is_none());
    }
    #[test]
    fn boot_help_requires_a_completed_usb_and_demo_has_no_power_actions() {
        let mut c = client();
        assert!(c.boot_guide("de".into()).is_err());
        c.opts.demo = true;
        assert_eq!(c.boot_guide("pl".into()).unwrap()["power"], false);
        let guide = receive(&mut c);
        assert!(guide["body"].as_str().unwrap().contains("ThinkPad"));
        assert_eq!(guide["mode"], "uefi");
        for act in [Action::Firmware, Action::Shutdown, Action::Startup] {
            for elevated in [false, true] {
                assert!(c.power(act, elevated, true, true).is_err());
            }
        }
        assert!(c.task.is_none());
    }
    #[test]
    fn write_cannot_be_cancelled_by_closing_the_window() {
        let mut c = client();
        c.writing = true;
        assert_eq!(c.call(Request::Close).unwrap()["event"], "busy");
        assert!(!c.closing);
    }
}
