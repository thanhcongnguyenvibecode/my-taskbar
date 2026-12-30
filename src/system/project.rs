//! What Windows+P chooses: which of the screens show something.

use windows::Win32::Devices::Display::*;

/// In the order they are offered: this PC's screen, both the same, both side by side, the other one.
const ALL: [SET_DISPLAY_CONFIG_FLAGS; 4] = [SDC_TOPOLOGY_INTERNAL, SDC_TOPOLOGY_CLONE, SDC_TOPOLOGY_EXTEND, SDC_TOPOLOGY_EXTERNAL];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Projection {
    /// Place in `ALL`.
    pub now: Option<usize>,
    /// Those that would work with the screens there are.
    pub usable: [bool; 4],
}

pub fn look() -> Projection {
    let usable = ALL.map(|t| unsafe { SetDisplayConfig(None, None, SDC_VALIDATE | t) } == 0);
    let now = topology().and_then(|t| ALL.iter().position(|a| a.0 == t.0 as u32));
    Projection { now, usable }
}

pub fn choose(i: usize) {
    if let Some(t) = ALL.get(i).filter(|_| look().usable[i]) {
        unsafe { SetDisplayConfig(None, None, SDC_APPLY | *t) };
    }
}

fn topology() -> Option<DISPLAYCONFIG_TOPOLOGY_ID> {
    unsafe {
        let (mut n, mut k) = (0, 0);
        GetDisplayConfigBufferSizes(QDC_DATABASE_CURRENT, &mut n, &mut k).ok().ok()?;
        let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); k as usize]);
        let mut t = DISPLAYCONFIG_TOPOLOGY_ID::default();
        QueryDisplayConfig(QDC_DATABASE_CURRENT, &mut n, paths.as_mut_ptr(), &mut k, modes.as_mut_ptr(), Some(&mut t)).ok().ok()?;
        Some(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_shown_now_is_possible() {
        // The flags to set a topology and the ids it is told with are the same numbers.
        assert_eq!(ALL.map(|a| a.0), [DISPLAYCONFIG_TOPOLOGY_INTERNAL, DISPLAYCONFIG_TOPOLOGY_CLONE, DISPLAYCONFIG_TOPOLOGY_EXTEND, DISPLAYCONFIG_TOPOLOGY_EXTERNAL].map(|t| t.0 as u32));
        let p = look();
        println!("{p:?}");
        assert!(p.now.is_none_or(|i| p.usable[i]));
    }
}
