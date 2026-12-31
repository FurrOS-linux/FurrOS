//! Validate reviewed repository files using ordinary and conditional requests.
use anyhow::{bail, Context, Result};
use furros_build_tools::{
    fetch::HOSTS,
    mirror_check::{
        packages::{Channel, Plan},
        Endpoint,
    },
};
use std::env;

const USAGE: &str =
    "Usage: verify_update_mirrors [--host HOST | --local-port PORT] [--metadata-only]
       [--rollout PREVIOUS | --stable-47 | --candidate-47]

Default: historical Arch and Ubuntu 4.6 feeds. --rollout verifies both Arch refreshes.
--stable-47 checks the archived 4.7 Arch files on stable and rolling paths.
--candidate-47 also checks the separate, approved Beta 5 inventory.
--local-port connects only to a staging server on 127.0.0.1.";
fn run() -> Result<()> {
    let mut args = env::args().skip(1);
    let mut server = None;
    let (mut stable, mut candidate, mut subset, mut rollout) = (false, false, false, None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            "--host" if server.is_none() => {
                let name = args.next().context(USAGE)?;
                let endpoint = Endpoint::project(&name)?;
                server = Some((name, endpoint))
            }
            "--local-port" if server.is_none() => {
                let port = args.next().context(USAGE)?.parse()?;
                server = Some(("127.0.0.1".into(), Endpoint::local(port)?))
            }
            "--metadata-only" => subset = true,
            "--stable-47" if !candidate && rollout.is_none() => stable = true,
            "--candidate-47" if !stable && rollout.is_none() => candidate = true,
            "--rollout" if !stable && !candidate && rollout.is_none() => {
                rollout = Some(args.next().context(USAGE)?)
            }
            _ => bail!(USAGE),
        }
    }
    let ch = if stable {
        Channel::Stable
    } else if candidate {
        Channel::Candidate
    } else {
        Channel::Legacy(rollout.as_deref())
    };
    let plan = Plan::new(ch, subset)?;
    let servers = if let Some(one) = server {
        vec![one]
    } else {
        HOSTS
            .into_iter()
            .map(|h| Ok((h.to_owned(), Endpoint::project(h)?)))
            .collect::<Result<Vec<_>>>()?
    };
    let mut errors = vec![];
    for (name, endpoint) in servers {
        match plan.verify(&endpoint) {
            Ok(n) => println!("{name}: {n} checks passed for {}", plan.label),
            Err(e) => errors.push(format!("{name}: {e:#}")),
        }
    }
    if !errors.is_empty() {
        bail!("{}", errors.join("\n"))
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e:#}");
        std::process::exit(1)
    }
}
