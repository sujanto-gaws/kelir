//! The versions of a specification this crate carries, and which of them
//! judges a definition (ADR-0057, [#1206]).
//!
//! JFSS and JWSS each say a conforming implementation accepts every definition
//! that validates against the meta-schema *for its declared `version`*. Until
//! ADR-0057 the crate held one meta-schema per specification and judged every
//! definition by it. Each specification now has a table, [`Carried`] entries
//! in ascending order, and two rules pick the entry:
//!
//! 1. **A definition declaring a carried version is judged by that entry.**
//! 2. **Any other is judged by the newest entry**: a version newer than the
//!    crate knows, one never published, one whose entry was removed, and a
//!    definition with no `version` at all, which that entry's meta-schema then
//!    refuses for lacking it.
//!
//! Rule 2 is what the crate did for every definition before, so with one
//! entry per table nothing is judged differently. **A tightening adds an
//! entry** and leaves the older one for the API Stability Policy's window;
//! removing the older entry is the moment rule 2 hands its definitions to the
//! newer rules.
//!
//! **A check written in Rust that differs between versions asks [`judging`]
//! which entry it is under.** None does today, so none takes it.
//!
//! [#1206]: https://github.com/sujanto-gaws/kelir/issues/1206

use std::cmp::Ordering;

/// One carried version of a specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Carried {
    /// The version, as a definition declares it: `"2.0.1"`.
    pub version: &'static str,
    /// Its meta-schema, a copy of `docs/schema/<spec>-meta-v<version>.json`.
    pub meta_schema: &'static str,
}

/// Where the entry that judges a definition declaring `declared` stands in
/// `carried`, and the entry. **`carried` is never empty**: a specification
/// with no version judges nothing.
pub fn judging<'a>(carried: &'a [Carried], declared: Option<&str>) -> (usize, &'a Carried) {
    let newest = carried.len() - 1;
    let at = declared
        .and_then(|declared| carried.iter().position(|entry| entry.version == declared))
        .unwrap_or(newest);

    (at, &carried[at])
}

/// `a.b.c` as three numbers, or `None` for anything else.
fn parts(version: &str) -> Option<[u64; 3]> {
    let mut numbers = version.split('.').map(|part| {
        // No sign, no space, no empty part: `u64::from_str` takes a `+`.
        (!part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| part.parse::<u64>().ok())
            .flatten()
    });
    let found = [numbers.next()??, numbers.next()??, numbers.next()??];

    numbers.next().is_none().then_some(found)
}

/// Why a table is not one [`judging`] can read, or `None` when it is: not
/// empty, every version three numbers of one major, strictly ascending.
pub fn fault_in(carried: &[Carried]) -> Option<String> {
    let Some(first) = carried.first() else {
        return Some("no version is carried".to_owned());
    };
    let major = parts(first.version).map(|numbers| numbers[0]);

    for entry in carried {
        match parts(entry.version) {
            None => return Some(format!("`{}` is not a.b.c", entry.version)),
            Some(numbers) if Some(numbers[0]) != major => {
                return Some(format!("`{}` is of another major", entry.version));
            }
            Some(_) => {}
        }
    }

    carried.windows(2).find_map(|pair| {
        (parts(pair[0].version).cmp(&parts(pair[1].version)) != Ordering::Less).then(|| {
            format!(
                "`{}` does not come before `{}`",
                pair[0].version, pair[1].version
            )
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &[Carried] = &[
        Carried {
            version: "2.0.1",
            meta_schema: "old",
        },
        Carried {
            version: "2.1.0",
            meta_schema: "new",
        },
    ];

    #[test]
    fn a_carried_version_is_judged_by_its_own_entry() {
        assert_eq!(judging(TWO, Some("2.0.1")), (0, &TWO[0]));
        assert_eq!(judging(TWO, Some("2.1.0")), (1, &TWO[1]));
    }

    /// Older, between, newer, another major, not a version, and none at all.
    #[test]
    fn any_other_version_is_judged_by_the_newest() {
        for declared in [
            Some("2.0.0"),
            Some("2.0.5"),
            Some("2.7.0"),
            Some("3.0.0"),
            Some("2.0.1 "),
            Some("v2.0.1"),
            Some("02.0.1"),
            Some(""),
            None,
        ] {
            assert_eq!(judging(TWO, declared), (1, &TWO[1]), "{declared:?}");
        }

        // With one entry, which is every table today, it judges everything.
        assert_eq!(judging(&TWO[..1], Some("2.7.0")), (0, &TWO[0]));
        assert_eq!(judging(&TWO[..1], None), (0, &TWO[0]));
    }

    #[test]
    fn a_table_is_ascending_versions_of_one_major() {
        let entry = |version| Carried {
            version,
            meta_schema: "",
        };

        assert_eq!(fault_in(TWO), None);
        assert_eq!(fault_in(&TWO[..1]), None);
        // Compared as numbers: 2.10.0 comes after 2.9.0.
        assert_eq!(fault_in(&[entry("2.9.0"), entry("2.10.0")]), None);

        for bad in [
            vec![],
            vec![entry("2.1.0"), entry("2.0.1")],
            vec![entry("2.0.1"), entry("2.0.1")],
            vec![entry("2.10.0"), entry("2.9.0")],
            vec![entry("1.9.0"), entry("2.0.0")],
            vec![entry("2.0")],
            vec![entry("2.0.1.0")],
            vec![entry("2.0.x")],
            vec![entry("+2.0.1")],
            vec![entry("2..1")],
        ] {
            assert!(fault_in(&bad).is_some(), "{bad:?}");
        }
    }
}
