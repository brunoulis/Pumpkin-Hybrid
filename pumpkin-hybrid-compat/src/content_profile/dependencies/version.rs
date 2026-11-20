//! Fabric version predicates used by the pinned server profile.

use std::cmp::Ordering;

pub(super) fn compare(left: &str, right: &str) -> Ordering {
    match (Version::parse(left), Version::parse(right)) {
        (Some(left), Some(right)) => left.compare(&right),
        _ => left.encode_utf16().cmp(right.encode_utf16()),
    }
}

pub(super) fn matches(actual: &str, range: &str) -> Option<bool> {
    let version = Version::parse(actual);
    range
        .split(' ')
        .map(|term| term.trim_matches(|character| character <= ' '))
        .filter(|term| !term.is_empty())
        .try_fold(true, |matched, term| {
            Some(matches_term(actual, version.as_ref(), term)? && matched)
        })
}

fn matches_term(actual: &str, version: Option<&Version<'_>>, term: &str) -> Option<bool> {
    if term == "*" {
        return Some(true);
    }
    let (operator, bound) = [">=", "<=", ">", "<", "~", "^", "="]
        .into_iter()
        .find_map(|operator| term.strip_prefix(operator).map(|bound| (operator, bound)))
        .unwrap_or(("=", term));
    if bound.is_empty() {
        return None;
    }

    let wildcard = |part| matches!(part, "x" | "X" | "*");
    let base = without_build(bound);
    if base.split('.').any(wildcard) {
        let prefix = base.split('.').take_while(|part| !wildcard(part)).count();
        if operator != "=" || prefix == 0 || !base.split('.').skip(prefix).all(wildcard) {
            return None;
        }
        let numbers = base
            .split('.')
            .take(prefix)
            .map(component)
            .collect::<Option<Vec<_>>>()?;
        return Some(version.is_some_and(|version| {
            numbers
                .iter()
                .enumerate()
                .all(|(i, expected)| version.number(i) == *expected)
        }));
    }

    let Some(expected) = Version::parse(bound) else {
        return match operator {
            ">" | "<" => None,
            _ => Some(actual == bound),
        };
    };
    let Some(version) = version else {
        return Some(false);
    };
    let order = version.compare(&expected);
    Some(match operator {
        ">=" => order.is_ge(),
        "<=" => order.is_le(),
        ">" => order.is_gt(),
        "<" => order.is_lt(),
        "~" => {
            order.is_ge()
                && version.number(0) == expected.number(0)
                && version.number(1) == expected.number(1)
        }
        "^" => order.is_ge() && version.number(0) == expected.number(0),
        _ => order.is_eq(),
    })
}

struct Version<'a> {
    numbers: Vec<i32>,
    prerelease: Option<&'a str>,
}

impl<'a> Version<'a> {
    fn parse(raw: &'a str) -> Option<Self> {
        let raw = without_build(raw);
        let (numbers, prerelease) = raw
            .split_once('-')
            .map_or((raw, None), |(base, pre)| (base, Some(pre)));
        let numbers = numbers
            .split('.')
            .map(component)
            .collect::<Option<Vec<_>>>()?;
        if let Some(pre) = prerelease
            && !pre.is_empty()
            && !pre.split('.').all(|part| {
                !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return None;
        }
        Some(Self {
            numbers,
            prerelease,
        })
    }

    fn number(&self, index: usize) -> i32 {
        self.numbers.get(index).copied().unwrap_or_default()
    }

    fn compare(&self, other: &Self) -> Ordering {
        for i in 0..self.numbers.len().max(other.numbers.len()) {
            let order = self.number(i).cmp(&other.number(i));
            if !order.is_eq() {
                return order;
            }
        }
        match (self.prerelease, other.prerelease) {
            (Some(left), Some(right)) => compare_prerelease(left, right),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        }
    }
}

fn without_build(version: &str) -> &str {
    version.split_once('+').map_or(version, |(base, _)| base)
}

fn component(part: &str) -> Option<i32> {
    if part.bytes().all(|byte| byte.is_ascii_digit()) {
        return part.parse().ok();
    }
    None
}

fn compare_prerelease(left: &str, right: &str) -> Ordering {
    let mut right = right.split_terminator('.');
    for part in left.split_terminator('.') {
        let Some(other) = right.next() else {
            return Ordering::Greater;
        };
        let order = compare_identifier(part, other);
        if !order.is_eq() {
            return order;
        }
    }
    if right.next().is_some() {
        Ordering::Less
    } else {
        Ordering::Equal
    }
}

fn compare_identifier(left: &str, right: &str) -> Ordering {
    fn numeric(part: &str) -> bool {
        (part == "0" || !part.starts_with('0')) && part.bytes().all(|b| b.is_ascii_digit())
    }
    match (numeric(left), numeric(right)) {
        (true, true) => left.len().cmp(&right.len()).then_with(|| left.cmp(right)),
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => left.cmp(right),
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn matches_fabric_loader_0_20_1_predicates() {
        for (version, range, expected) in [
            ("26.3", "~26.3", true),
            ("26.3", "~26.3-", true),
            ("26.3", ">=26.1-", true),
            ("26.3-pre.2", "~26.3-", true),
            ("26.3-pre.2", "~26.3", false),
            ("1.2-pre.2", "1.2.x", true),
            ("0.20.1", "0.20.x+build", true),
            ("8.0.27+c8357e785d", ">=5.1.0", true),
            ("0.166.2+26.3", ">=0.159.1+26.3", true),
            ("26.3", ">=26.3- <26.4", true),
            ("26.3", "26.3\t<26.4", false),
            ("2.3.4+release", "~2.3 >=2.3.4", true),
            ("25", ">25", false),
            ("25", "25.0.0", true),
            ("1.2.3-rc.10", ">1.2.3-rc.2", true),
            ("1.2.3-rc.10", "<1.2.3", true),
            ("0.20.1", "^0.19", true),
        ] {
            assert_eq!(matches(version, range), Some(expected), "{version} {range}");
        }
    }
}
