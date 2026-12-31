//! Reserve a single BootNext. Existing BootOrder, BootCurrent, BootNext and
//! third-party options are owned by the firmware, never by the downloader.
use super::*;

pub(super) trait Firmware {
    fn order(&self) -> Result<Vec<u8>>;
    fn current(&self) -> Result<Option<u16>>;
    fn next(&self) -> Result<Option<u16>>;
    fn secure_boot_off(&self) -> Result<bool>;
    fn entry(&self, slot: u16) -> Result<Option<Vec<u8>>>;
    fn set_entry(&mut self, slot: u16, data: Option<&[u8]>) -> Result<()>;
    fn set_next(&mut self, slot: Option<u16>) -> Result<()>;
}

fn free(order: &[u8], current: Option<u16>, slot: u16) -> bool {
    current != Some(slot) && !order.as_chunks::<2>().0.contains(&slot.to_le_bytes())
}

struct Selection {
    slot: u16,
    entry: Vec<u8>,
    order: Vec<u8>,
    reuse: bool,
    created: bool,
    selected: bool,
}
impl Selection {
    fn plan(fw: &impl Firmware, target: &esp::Target) -> Result<Self> {
        let order = fw.order()?;
        ensure!(
            !order.is_empty()
                && order.len().is_multiple_of(2)
                && fw.next()?.is_none()
                && fw.secure_boot_off()?,
            "Cannot schedule Live for the next boot"
        );
        let current = fw.current()?;
        let entry = target.option();
        let mut unused = None;
        let mut existing = None;
        for i in 0xf400..=0xf40f {
            if !free(&order, current, i) {
                continue;
            }
            match fw.entry(i)? {
                Some(data) if data == entry => {
                    existing = Some(i);
                    break;
                }
                None if unused.is_none() => unused = Some(i),
                _ => {}
            }
        }
        let slot = existing.or(unused).context("No unused FurrOS slot")?;
        Ok(Self {
            slot,
            entry,
            order,
            reuse: existing.is_some(),
            created: false,
            selected: false,
        })
    }

    fn unchanged(&self, fw: &impl Firmware, expected: Option<u16>) -> Result<()> {
        ensure!(
            fw.order()? == self.order
                && free(&self.order, fw.current()?, self.slot)
                && fw.next()? == expected
                && fw.secure_boot_off()?,
            "Boot policy changed"
        );
        Ok(())
    }

    fn apply(&mut self, fw: &mut impl Firmware) -> Result<()> {
        self.unchanged(fw, None)?;
        if !self.reuse {
            ensure!(fw.entry(self.slot)?.is_none(), "Boot slot now occupied");
            fw.set_entry(self.slot, Some(&self.entry))?;
            self.created = true;
        }
        ensure!(
            fw.entry(self.slot)?.as_ref() == Some(&self.entry),
            "Firmware entry not confirmed"
        );
        self.unchanged(fw, None)?;
        fw.set_next(Some(self.slot))?;
        self.selected = true;
        self.unchanged(fw, Some(self.slot))?;
        ensure!(
            fw.entry(self.slot)?.as_ref() == Some(&self.entry),
            "Boot entry changed"
        );
        Ok(())
    }

    fn rollback(&self, fw: &mut impl Firmware) -> Result<()> {
        if self.selected && fw.next()? == Some(self.slot) {
            ensure!(
                fw.entry(self.slot)?.as_ref() == Some(&self.entry),
                "Entry changed under selection"
            );
            fw.set_next(None)?;
            ensure!(
                fw.next()? != Some(self.slot),
                "One-time selection remains active"
            );
        }
        if self.created && fw.entry(self.slot)?.as_ref() == Some(&self.entry) {
            ensure!(
                fw.next()? != Some(self.slot)
                    && fw.order()? == self.order
                    && free(&self.order, fw.current()?, self.slot),
                "Entry still in use"
            );
            fw.set_entry(self.slot, None)?;
            ensure!(
                fw.entry(self.slot)?.as_ref() != Some(&self.entry),
                "Live entry remains"
            );
        }
        Ok(())
    }
}

pub(super) fn restart(
    fw: &mut impl Firmware,
    target: &esp::Target,
    reboot: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let mut choice = Selection::plan(fw, target)?;
    if let Err(cause) = choice.apply(fw).and_then(|_| reboot()) {
        if choice.rollback(fw).is_err() {
            return Err(recovery(cause, "Could not confirm firmware recovery"));
        }
        return Err(cause);
    }
    Ok(())
}
