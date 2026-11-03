//! Pure Intruder planning, payload expansion and response analysis.

pub(crate) const MARKER: char = '§';
pub(crate) const MARKER_LEN: usize = 2;
const MAX_SHOTS: usize = 20_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Attack {
    #[default]
    Sniper,
    Pitchfork,
    ClusterBomb,
    BatteringRam,
}
impl Attack {
    pub(crate) const ALL: [Self; 4] = [
        Self::Sniper,
        Self::Pitchfork,
        Self::ClusterBomb,
        Self::BatteringRam,
    ];
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shot {
    pub(crate) payload: String,
    pub(crate) request: String,
}
pub(crate) fn markers(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut open: Option<usize> = None;
    for (i, ch) in text.char_indices() {
        if ch == MARKER {
            match open.take() {
                Some(start) => ranges.push(start..i + ch.len_utf8()),
                None => open = Some(i),
            }
        }
    }
    ranges
}
fn substitute(template: &str, spans: &[std::ops::Range<usize>], values: &[&str]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut pos = 0;
    for (range, value) in spans.iter().zip(values) {
        out.push_str(&template[pos..range.start]);
        out.push_str(value);
        pos = range.end;
    }
    out.push_str(&template[pos..]);
    out
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PayloadSpec {
    Numbers { from: i64, to: i64, step: i64 },
}
impl PayloadSpec {
    pub(crate) fn expand_limited(&self) -> (Vec<String>, bool) {
        match self {
            Self::Numbers { from, to, step } => {
                let step = i128::from(*step).abs().max(1);
                let mut out = Vec::new();
                let mut value = i128::from(*from);
                let end = i128::from(*to);
                let ascending = to >= from;
                while (ascending && value <= end) || (!ascending && value >= end) {
                    if out.len() >= MAX_SHOTS {
                        return (out, true);
                    }
                    out.push(value.to_string());
                    let next = if ascending {
                        value.checked_add(step)
                    } else {
                        value.checked_sub(step)
                    };
                    match next {
                        Some(next) => value = next,
                        None => break,
                    }
                }
                (out, false)
            }
        }
    }
}
fn set_for(sets: &[Vec<String>], i: usize) -> &[String] {
    sets.get(i)
        .or_else(|| sets.last())
        .map(Vec::as_slice)
        .unwrap_or(&[])
}
fn plan(template: &str, attack: Attack, sets: &[Vec<String>]) -> Vec<Shot> {
    let spans = markers(template);
    let n = spans.len();
    if n == 0 || sets.iter().all(|set| set.is_empty()) {
        return Vec::new();
    }
    let inner: Vec<&str> = spans
        .iter()
        .map(|range| &template[range.start + MARKER_LEN..range.end - MARKER_LEN])
        .collect();
    let mut shots = Vec::new();
    match attack {
        Attack::Sniper => {
            let list = set_for(sets, 0);
            for i in 0..n {
                for payload in list {
                    let values: Vec<&str> = (0..n)
                        .map(|j| if j == i { payload.as_str() } else { inner[j] })
                        .collect();
                    shots.push(Shot {
                        payload: payload.clone(),
                        request: substitute(template, &spans, &values),
                    });
                    if shots.len() >= MAX_SHOTS {
                        return shots;
                    }
                }
            }
        }
        Attack::Pitchfork => {
            let lists: Vec<&[String]> = (0..n).map(|i| set_for(sets, i)).collect();
            let rounds = lists.iter().map(|list| list.len()).min().unwrap_or(0);
            for round in 0..rounds {
                let values: Vec<&str> = lists.iter().map(|list| list[round].as_str()).collect();
                shots.push(Shot {
                    payload: values.join(" / "),
                    request: substitute(template, &spans, &values),
                });
                if shots.len() >= MAX_SHOTS {
                    return shots;
                }
            }
        }
        Attack::ClusterBomb => {
            let lists: Vec<&[String]> = (0..n).map(|i| set_for(sets, i)).collect();
            if lists.iter().any(|list| list.is_empty()) {
                return shots;
            }
            let mut combo = vec![0usize; n];
            'outer: loop {
                let values: Vec<&str> = combo
                    .iter()
                    .enumerate()
                    .map(|(i, &k)| lists[i][k].as_str())
                    .collect();
                shots.push(Shot {
                    payload: values.join(" / "),
                    request: substitute(template, &spans, &values),
                });
                if shots.len() >= MAX_SHOTS {
                    return shots;
                }
                let mut i = n;
                loop {
                    if i == 0 {
                        break 'outer;
                    }
                    i -= 1;
                    combo[i] += 1;
                    if combo[i] < lists[i].len() {
                        break;
                    }
                    combo[i] = 0;
                }
            }
        }
        Attack::BatteringRam => {
            let list = set_for(sets, 0);
            for payload in list.iter().take(MAX_SHOTS) {
                let values = vec![payload.as_str(); n];
                shots.push(Shot {
                    payload: payload.clone(),
                    request: substitute(template, &spans, &values),
                });
            }
        }
    }
    shots
}
pub(crate) fn plan_details(
    template: &str,
    attack: Attack,
    sets: &[Vec<String>],
) -> (Vec<Shot>, usize) {
    let n = markers(template).len();
    let lists: Vec<&[String]> = (0..n).map(|i| set_for(sets, i)).collect();
    let total = if n == 0 {
        0
    } else {
        match attack {
            Attack::Sniper => n.saturating_mul(set_for(sets, 0).len()),
            Attack::Pitchfork => lists.iter().map(|list| list.len()).min().unwrap_or(0),
            Attack::ClusterBomb => {
                if lists.iter().any(|list| list.is_empty()) {
                    0
                } else {
                    lists
                        .iter()
                        .fold(1usize, |count, list| count.saturating_mul(list.len()))
                }
            }
            Attack::BatteringRam => set_for(sets, 0).len(),
        }
    };
    (plan(template, attack, sets), total)
}
pub(crate) fn grep_terms(text: &str) -> Vec<String> {
    text.split([',', '\n'])
        .map(str::trim)
        .filter(|term| !term.is_empty())
        .map(str::to_string)
        .collect()
}
pub(crate) fn parse_number_spec(text: &str) -> Option<PayloadSpec> {
    let text = text.trim();
    let (range, step) = match text.split_once(':') {
        Some((range, step)) => (range, step.trim().parse::<i64>().ok().unwrap_or(1)),
        None => (text, 1),
    };
    let (from, to) = range.split_once('-')?;
    let from = from.trim().parse::<i64>().ok()?;
    let to = to.trim().parse::<i64>().ok()?;
    Some(PayloadSpec::Numbers { from, to, step })
}
pub(crate) fn grep_hit(response: &str, terms: &[String]) -> bool {
    if terms.is_empty() {
        return false;
    }
    let haystack = response.to_ascii_lowercase();
    terms
        .iter()
        .any(|term| !term.is_empty() && haystack.contains(&term.to_ascii_lowercase()))
}
pub(crate) fn grep_pull(response: &str, regex: &regex::Regex) -> Option<String> {
    let captures = regex.captures(response)?;
    let group = captures.get(1).or_else(|| captures.get(0))?;
    Some(group.as_str().to_string())
}
pub(crate) fn outliers(lengths: &[usize]) -> Vec<bool> {
    let n = lengths.len();
    let mut flags = vec![false; n];
    if n < 4 {
        return flags;
    }
    let values: Vec<f64> = lengths.iter().map(|&l| l as f64).collect();
    let center = median(&values);
    let deviations: Vec<f64> = values.iter().map(|value| (value - center).abs()).collect();
    let mad = median(&deviations);
    if mad > 0.0 {
        for (i, value) in values.iter().enumerate() {
            let score = 0.6745 * (value - center) / mad;
            if score.abs() > 3.5 {
                flags[i] = true;
            }
        }
    } else {
        let mean_ad = deviations.iter().sum::<f64>() / n as f64;
        if mean_ad > 0.0 {
            for (i, value) in values.iter().enumerate() {
                if (value - center).abs() > 3.0 * mean_ad {
                    flags[i] = true;
                }
            }
        }
    }
    flags
}
fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    } else {
        sorted[mid]
    }
}
