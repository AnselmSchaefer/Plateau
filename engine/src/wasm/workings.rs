//! The canonical ABI of an element's `workings` (ISLAND_PLAN.md, I5): one record, read whole and
//! checked before anything of it is used.
use super::{Bytes, FUEL_TO_DESCRIBE, Wasm};
use crate::Result;
use crate::workings::{Deed, Grip, Hearth, Mill, Plug, Seeding, Shaft, Socket, Stroke, Tank, Tinder, WaterWheel, Workings};
use wasmtime::format_err;

impl Wasm {
    pub(super) fn read_workings(&mut self) -> Result<Workings> {
        let Some((call, post)) = self.workings.clone() else { return Ok(Workings::default()) };
        self.fuel(|_| FUEL_TO_DESCRIBE)?;
        let ret = call.call(&mut self.store, ())?;
        let out = read(Bytes(self.memory.data(&self.store)), ret)?;
        post.call(&mut self.store, ret)?;
        let controls = crate::Region::affordances(self)?.controls.len();
        let parts = crate::Region::parts(self)?.parts.len();
        out.check(controls, parts)?;
        Ok(out)
    }
}

/// 272 bytes at `at`: three lists, then eight options, each with its tag before it.
fn read(d: Bytes<'_>, at: u32) -> Result<Workings> {
    d.slice(at, 1, 272)?;
    let short = |at: u32| -> Result<u16> { Ok(u16::from_le_bytes(d.slice(at, 2, 1)?.try_into().unwrap())) };
    let flag = |at: u32| -> Result<bool> {
        match d.slice(at, 1, 1)?[0] {
            0 => Ok(false),
            1 => Ok(true),
            n => Err(format_err!("a tag of its workings was {n}")),
        }
    };
    let long = |at: u32| -> Result<u64> { Ok(u64::from_le_bytes(d.slice(at, 1, 8)?.try_into().unwrap())) };
    let point = |at: u32| -> Result<[f32; 3]> { Ok([d.f32(at)?, d.f32(at + 4)?, d.f32(at + 8)?]) };
    let list = |at: u32, what: &str, size: usize| -> Result<Vec<u32>> {
        let (p, n) = (d.u32(at)?, d.u32(at + 4)? as usize);
        if n > Workings::MOST {
            return Err(format_err!("the element has {n} {what}, at most {}", Workings::MOST));
        }
        d.slice(p, n, size)?;
        Ok((0..n as u32).map(|k| p + k * size as u32).collect())
    };
    let mut out = Workings::default();
    for b in list(at, "grips", 44)? {
        out.grips.push(Grip { id: short(b)?, name: d.name(b + 4)?, at: point(b + 12)?, along: point(b + 24)?, across: d.f32(b + 36)?, lasts: d.u32(b + 40)? });
    }
    for b in list(at + 8, "strokes", 60)? {
        let deed = d.slice(b + 12, 1, 1)?[0];
        out.strokes.push(Stroke {
            id: short(b)?,
            name: d.name(b + 4)?,
            deed: *Deed::ALL.get(deed as usize).ok_or_else(|| format_err!("a stroke is of kind {deed}, which is not one of the engine's"))?,
            control: if flag(b + 16)? { Some(d.u32(b + 20)?) } else { None },
            at: point(b + 24)?,
            radius: d.f32(b + 36)?,
            length: d.f32(b + 40)?,
            every: d.u32(b + 44)?,
            part: short(b + 48)?,
            lasts: d.u32(b + 52)?,
            spends: d.f32(b + 56)?,
        });
    }
    for b in list(at + 16, "sockets", 40)? {
        out.sockets.push(Socket { id: short(b)?, name: d.name(b + 4)?, fits: d.name(b + 12)?, at: point(b + 20)?, heaviest: d.f32(b + 32)?, drives: d.u32(b + 36)? });
    }
    if flag(at + 24)? {
        out.plug = Some(Plug { id: short(at + 28)?, fits: d.name(at + 32)?, at: point(at + 40)? });
    }
    if flag(at + 52)? {
        out.tank = Some(Tank { holds: d.f32(at + 56)?, begins: d.f32(at + 60)?, burns: d.u32(at + 64)? });
    }
    if flag(at + 68)? {
        out.hearth = Some(Hearth { at: point(at + 72)?, watts: d.f32(at + 84)?, reach: d.f32(at + 88)?, lit: flag(at + 92)? });
    }
    if flag(at + 96)? {
        out.tinder = Some(Tinder { ignites: d.f32(at + 100)?, damp: d.f32(at + 104)?, keeps: d.f32(at + 108)? });
    }
    if flag(at + 112)? {
        out.water_wheel = Some(WaterWheel { at: point(at + 116)?, axis: point(at + 128)?, radius: d.f32(at + 140)?, width: d.f32(at + 144)? });
    }
    if flag(at + 148)? {
        out.shaft = Some(Shaft { id: short(at + 152)?, at: point(at + 156)?, reach: d.f32(at + 168)? });
    }
    if flag(at + 172)? {
        out.mill = Some(Mill {
            id: short(at + 176)?,
            name: d.name(at + 180)?,
            at: point(at + 188)?,
            half: point(at + 200)?,
            takes: d.u32(at + 212)?,
            piece: d.f32(at + 216)?,
            kerf: d.f32(at + 220)?,
            work: d.f32(at + 224)?,
        });
    }
    if flag(at + 232)? {
        out.seeding = Some(Seeding {
            child: short(at + 240)?,
            spread: d.f32(at + 244)?,
            holds: long(at + 248)?,
            costs: long(at + 256)?,
            ends: if flag(at + 264)? { Some(short(at + 266)?) } else { None },
        });
    }
    Ok(out)
}
