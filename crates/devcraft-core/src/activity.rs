//! GitHub activity, this week against last week, read live through `gh`.
//!
//! Two rolling 7-day windows ending now (never calendar weeks, so a part week is
//! never set against a full one). Everything goes through `gh api graphql`, read
//! only, with the account `gh auth` is signed in as. The last snapshot is cached
//! in `{workspace}/.devcraft/github_activity.json`; follower counts have no dates
//! on GitHub, so each collect adds one point to
//! `{workspace}/.devcraft/followers_history.json` (a second collect on the same
//! UTC day replaces that day's point).

use chrono::{DateTime, Duration, NaiveDate, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Stars and forks are read newest first, this many per repo. A repo with more
/// new ones than this in two weeks is undercounted; the snapshot says so.
const STARS_PER_REPO: usize = 40;
const FORKS_PER_REPO: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Pair {
    pub key: String,
    pub label: String,
    pub group: String,
    pub this_week: u64,
    pub last_week: u64,
}

impl Pair {
    pub fn change(&self) -> i64 {
        self.this_week as i64 - self.last_week as i64
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DayCount {
    pub day: String,
    pub count: u64,
    pub this_week: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RepoPair {
    pub repo: String,
    pub this_week: u64,
    pub last_week: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReleaseRow {
    pub repo: String,
    pub tag: String,
    pub published: String,
    pub this_week: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FollowerPoint {
    pub at: String,
    pub followers: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Activity {
    pub login: String,
    pub generated: String,
    pub this_from: String,
    pub last_from: String,
    pub kpis: Vec<Pair>,
    pub daily: Vec<DayCount>,
    pub repos: Vec<RepoPair>,
    pub releases: Vec<ReleaseRow>,
    pub followers: u64,
    pub owned_repos: u64,
    pub followers_history: Vec<FollowerPoint>,
    #[serde(default)]
    pub notes: Vec<String>,
}

impl Activity {
    pub fn kpi(&self, key: &str) -> Option<&Pair> {
        self.kpis.iter().find(|p| p.key == key)
    }

    /// Hours since this snapshot was taken, when the stamp parses.
    pub fn age_hours(&self, now: DateTime<Utc>) -> Option<i64> {
        DateTime::parse_from_rfc3339(&self.generated)
            .ok()
            .map(|t| (now - t.with_timezone(&Utc)).num_hours())
    }

    /// Change against the previous follower point, and that point's stamp.
    pub fn follower_change(&self) -> Option<(i64, String)> {
        let n = self.followers_history.len();
        if n < 2 {
            return None;
        }
        let last = &self.followers_history[n - 1];
        let prev = &self.followers_history[n - 2];
        Some((
            last.followers as i64 - prev.followers as i64,
            prev.at.clone(),
        ))
    }
}

pub fn cache_path(root: &Path) -> PathBuf {
    root.join(".devcraft").join("github_activity.json")
}

pub fn history_path(root: &Path) -> PathBuf {
    root.join(".devcraft").join("followers_history.json")
}

pub fn load_cached(root: &Path) -> Option<Activity> {
    let text = std::fs::read_to_string(cache_path(root)).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn load_history(root: &Path) -> Vec<FollowerPoint> {
    std::fs::read_to_string(history_path(root))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn iso(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Add one follower point; a point already on the same UTC day is replaced.
pub fn merge_history(mut hist: Vec<FollowerPoint>, at: &str, followers: u64) -> Vec<FollowerPoint> {
    let day = at.get(..10).unwrap_or(at).to_string();
    hist.retain(|p| p.at.get(..10).unwrap_or(&p.at) != day);
    hist.push(FollowerPoint {
        at: at.to_string(),
        followers,
    });
    hist.sort_by(|a, b| a.at.cmp(&b.at));
    hist
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Window {
    This,
    Last,
}

/// Which window a timestamp falls in: `(t1, now]` is this week, `(t0, t1]` last.
pub fn window_of(
    ts: &str,
    t0: DateTime<Utc>,
    t1: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Option<Window> {
    let t = DateTime::parse_from_rfc3339(ts).ok()?.with_timezone(&Utc);
    if t > t1 && t <= now {
        Some(Window::This)
    } else if t > t0 && t <= t1 {
        Some(Window::Last)
    } else {
        None
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct Counts {
    pub this_week: u64,
    pub last_week: u64,
}

impl Counts {
    fn bump(&mut self, w: Window) {
        match w {
            Window::This => self.this_week += 1,
            Window::Last => self.last_week += 1,
        }
    }
}

#[derive(Default, Debug)]
pub struct RepoTally {
    pub repos_created: Counts,
    pub releases: Counts,
    pub stars: Counts,
    pub forks: Counts,
    pub release_rows: Vec<ReleaseRow>,
    pub capped: Vec<String>,
}

/// Count creations, releases, stars and forks over repository nodes as the
/// GraphQL query below returns them.
pub fn tally_repos(
    nodes: &[Value],
    t0: DateTime<Utc>,
    t1: DateTime<Utc>,
    now: DateTime<Utc>,
) -> RepoTally {
    let mut out = RepoTally::default();
    for node in nodes {
        let name = node["name"].as_str().unwrap_or("").to_string();
        if let Some(w) = node["createdAt"]
            .as_str()
            .and_then(|s| window_of(s, t0, t1, now))
        {
            out.repos_created.bump(w);
        }
        for rel in node["releases"]["nodes"].as_array().into_iter().flatten() {
            let ts = rel["publishedAt"]
                .as_str()
                .or_else(|| rel["createdAt"].as_str())
                .unwrap_or("");
            if let Some(w) = window_of(ts, t0, t1, now) {
                out.releases.bump(w);
                out.release_rows.push(ReleaseRow {
                    repo: name.clone(),
                    tag: rel["tagName"].as_str().unwrap_or("").to_string(),
                    published: ts.get(..10).unwrap_or(ts).to_string(),
                    this_week: w == Window::This,
                });
            }
        }
        let stars = node["stargazers"]["edges"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut in_range = 0;
        for edge in &stars {
            if let Some(w) = edge["starredAt"]
                .as_str()
                .and_then(|s| window_of(s, t0, t1, now))
            {
                out.stars.bump(w);
                in_range += 1;
            }
        }
        if stars.len() >= STARS_PER_REPO && in_range >= STARS_PER_REPO {
            out.capped
                .push(format!("{name}: stars capped at {STARS_PER_REPO}"));
        }
        let forks = node["forks"]["nodes"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut in_range = 0;
        for fork in &forks {
            if let Some(w) = fork["createdAt"]
                .as_str()
                .and_then(|s| window_of(s, t0, t1, now))
            {
                out.forks.bump(w);
                in_range += 1;
            }
        }
        if forks.len() >= FORKS_PER_REPO && in_range >= FORKS_PER_REPO {
            out.capped
                .push(format!("{name}: forks capped at {FORKS_PER_REPO}"));
        }
    }
    out.release_rows
        .sort_by(|a, b| b.published.cmp(&a.published).then(a.repo.cmp(&b.repo)));
    out
}

/// Commits per repository from two `commitContributionsByRepository` lists,
/// sorted by this week, then last week, then name.
pub fn merge_repo_commits(this: &Value, last: &Value) -> Vec<RepoPair> {
    let mut map: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for (list, this_side) in [(this, true), (last, false)] {
        for e in list.as_array().into_iter().flatten() {
            let name = e["repository"]["name"].as_str().unwrap_or("").to_string();
            let n = e["contributions"]["totalCount"].as_u64().unwrap_or(0);
            let slot = map.entry(name).or_default();
            if this_side {
                slot.0 += n;
            } else {
                slot.1 += n;
            }
        }
    }
    let mut rows: Vec<RepoPair> = map
        .into_iter()
        .map(|(repo, (a, b))| RepoPair {
            repo,
            this_week: a,
            last_week: b,
        })
        .collect();
    rows.sort_by(|p, q| {
        q.this_week
            .cmp(&p.this_week)
            .then(q.last_week.cmp(&p.last_week))
            .then(p.repo.cmp(&q.repo))
    });
    rows
}

/// Daily contribution counts for every calendar day from `t0` to `now`.
pub fn daily_from_calendars(
    cals: &[&Value],
    t1: DateTime<Utc>,
    t0: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Vec<DayCount> {
    let mut by_day: BTreeMap<String, u64> = BTreeMap::new();
    for cal in cals {
        for week in cal["weeks"].as_array().into_iter().flatten() {
            for d in week["contributionDays"].as_array().into_iter().flatten() {
                let day = d["date"].as_str().unwrap_or("").to_string();
                let n = d["contributionCount"].as_u64().unwrap_or(0);
                let slot = by_day.entry(day).or_default();
                *slot = (*slot).max(n);
            }
        }
    }
    let mut out = Vec::new();
    let mut day: NaiveDate = t0.date_naive();
    let end = now.date_naive();
    let edge = t1.date_naive();
    while day <= end {
        let key = day.format("%Y-%m-%d").to_string();
        out.push(DayCount {
            count: by_day.get(&key).copied().unwrap_or(0),
            this_week: day > edge,
            day: key,
        });
        match day.succ_opt() {
            Some(next) => day = next,
            None => break,
        }
    }
    out
}

fn gh_graphql(query: &str, vars: &[(&str, &str)]) -> Result<Value, String> {
    let mut cmd = Command::new("gh");
    cmd.args(["api", "graphql", "-f"])
        .arg(format!("query={query}"));
    for (k, v) in vars {
        cmd.arg("-f").arg(format!("{k}={v}"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("gh did not run: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("gh refused: {}", err.trim()));
    }
    let v: Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("gh output is not JSON: {e}"))?;
    if let Some(errs) = v.get("errors") {
        return Err(format!("GitHub said: {errs}"));
    }
    Ok(v["data"].clone())
}

const CONTRIB_Q: &str = "query($login:String!,$from:DateTime!,$to:DateTime!){user(login:$login){contributionsCollection(from:$from,to:$to){totalCommitContributions commitContributionsByRepository(maxRepositories:100){repository{name} contributions{totalCount}} contributionCalendar{weeks{contributionDays{date contributionCount}}}}}}";

const REPOS_Q: &str = "query($cursor:String){viewer{followers{totalCount} repositories(first:100,after:$cursor,ownerAffiliations:OWNER){pageInfo{hasNextPage endCursor} nodes{name createdAt releases(first:10,orderBy:{field:CREATED_AT,direction:DESC}){nodes{tagName publishedAt createdAt}} stargazers(first:40,orderBy:{field:STARRED_AT,direction:DESC}){edges{starredAt}} forks(first:20,orderBy:{field:CREATED_AT,direction:DESC}){nodes{createdAt}}}}}}";

const REPOS_Q_FIRST: &str = "query{viewer{followers{totalCount} repositories(first:100,ownerAffiliations:OWNER){pageInfo{hasNextPage endCursor} nodes{name createdAt releases(first:10,orderBy:{field:CREATED_AT,direction:DESC}){nodes{tagName publishedAt createdAt}} stargazers(first:40,orderBy:{field:STARRED_AT,direction:DESC}){edges{starredAt}} forks(first:20,orderBy:{field:CREATED_AT,direction:DESC}){nodes{createdAt}}}}}}";

const SEARCH_Q: &str = "query($q:String!){search(query:$q,type:ISSUE,first:1){issueCount}}";

fn search_count(q: &str) -> Result<u64, String> {
    let d = gh_graphql(SEARCH_Q, &[("q", q)])?;
    Ok(d["search"]["issueCount"].as_u64().unwrap_or(0))
}

/// Read both windows from GitHub, update the follower history and the cache.
/// Slow (about half a minute for 400 repos): run it off the UI thread.
pub fn collect(root: &Path, login: &str) -> Result<Activity, String> {
    let login = login.trim();
    if login.is_empty() {
        return Err("no GitHub account: run setup or sign in with gh".into());
    }
    let now = Utc::now();
    let t1 = now - Duration::days(7);
    let t0 = now - Duration::days(14);
    let (now_s, t1_s, t0_s) = (iso(now), iso(t1), iso(t0));

    let this = gh_graphql(
        CONTRIB_Q,
        &[("login", login), ("from", &t1_s), ("to", &now_s)],
    )?;
    let last = gh_graphql(
        CONTRIB_Q,
        &[("login", login), ("from", &t0_s), ("to", &t1_s)],
    )?;
    let cc_this = &this["user"]["contributionsCollection"];
    let cc_last = &last["user"]["contributionsCollection"];
    if cc_this.is_null() {
        return Err(format!("GitHub has no user {login}"));
    }

    let mut nodes: Vec<Value> = Vec::new();
    let mut followers = 0;
    let mut cursor: Option<String> = None;
    for _ in 0..50 {
        let page = match &cursor {
            None => gh_graphql(REPOS_Q_FIRST, &[])?,
            Some(c) => gh_graphql(REPOS_Q, &[("cursor", c)])?,
        };
        followers = page["viewer"]["followers"]["totalCount"]
            .as_u64()
            .unwrap_or(0);
        let repos = &page["viewer"]["repositories"];
        nodes.extend(repos["nodes"].as_array().cloned().unwrap_or_default());
        if repos["pageInfo"]["hasNextPage"].as_bool() != Some(true) {
            break;
        }
        cursor = repos["pageInfo"]["endCursor"].as_str().map(String::from);
        if cursor.is_none() {
            break;
        }
    }
    let tally = tally_repos(&nodes, t0, t1, now);

    let range_this = format!("{t1_s}..{now_s}");
    let range_last = format!("{t0_s}..{t1_s}");
    let search = |what: &str| -> Result<Counts, String> {
        Ok(Counts {
            this_week: search_count(&what.replace("{R}", &range_this))?,
            last_week: search_count(&what.replace("{R}", &range_last))?,
        })
    };
    let issues_opened = search(&format!("author:{login} is:issue created:{{R}}"))?;
    let issues_closed = search(&format!("user:{login} is:issue closed:{{R}}"))?;
    let prs_opened = search(&format!("author:{login} is:pr created:{{R}}"))?;
    let prs_merged = search(&format!("author:{login} is:pr merged:{{R}}"))?;

    let pair = |key: &str, label: &str, group: &str, c: Counts| Pair {
        key: key.into(),
        label: label.into(),
        group: group.into(),
        this_week: c.this_week,
        last_week: c.last_week,
    };
    let commits = Counts {
        this_week: cc_this["totalCommitContributions"].as_u64().unwrap_or(0),
        last_week: cc_last["totalCommitContributions"].as_u64().unwrap_or(0),
    };
    let kpis = vec![
        pair("commits", "Commits", "Activity", commits),
        pair(
            "repos_created",
            "New repos",
            "Shipping",
            tally.repos_created,
        ),
        pair("releases", "Releases", "Shipping", tally.releases),
        pair("stars", "New stars", "Reach", tally.stars),
        pair("forks", "New forks", "Reach", tally.forks),
        pair(
            "issues_opened",
            "Issues opened",
            "Issues & PRs",
            issues_opened,
        ),
        pair(
            "issues_closed",
            "Issues closed",
            "Issues & PRs",
            issues_closed,
        ),
        pair("prs_opened", "PRs opened", "Issues & PRs", prs_opened),
        pair("prs_merged", "PRs merged", "Issues & PRs", prs_merged),
    ];

    let history = merge_history(load_history(root), &now_s, followers);
    let activity = Activity {
        login: login.to_string(),
        generated: now_s,
        this_from: t1_s,
        last_from: t0_s,
        kpis,
        daily: daily_from_calendars(
            &[
                &cc_last["contributionCalendar"],
                &cc_this["contributionCalendar"],
            ],
            t1,
            t0,
            now,
        ),
        repos: merge_repo_commits(
            &cc_this["commitContributionsByRepository"],
            &cc_last["commitContributionsByRepository"],
        ),
        releases: tally.release_rows,
        followers,
        owned_repos: nodes.len() as u64,
        followers_history: history.clone(),
        notes: tally.capped,
    };
    save(root, &activity, &history)?;
    Ok(activity)
}

fn save(root: &Path, activity: &Activity, history: &[FollowerPoint]) -> Result<(), String> {
    let dir = root.join(".devcraft");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let a = serde_json::to_string_pretty(activity).map_err(|e| e.to_string())?;
    let h = serde_json::to_string_pretty(history).map_err(|e| e.to_string())?;
    std::fs::write(history_path(root), h).map_err(|e| e.to_string())?;
    std::fs::write(cache_path(root), a).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(s: &str) -> Result<DateTime<Utc>, String> {
        DateTime::parse_from_rfc3339(s)
            .map(|t| t.with_timezone(&Utc))
            .map_err(|e| e.to_string())
    }

    #[test]
    fn windows_are_half_open() -> Result<(), String> {
        let now = at("2026-11-28T12:00:00Z")?;
        let t1 = at("2026-11-21T12:00:00Z")?;
        let t0 = at("2026-11-14T12:00:00Z")?;
        assert_eq!(
            window_of("2026-11-28T12:00:00Z", t0, t1, now),
            Some(Window::This)
        );
        assert_eq!(
            window_of("2026-11-21T12:00:00Z", t0, t1, now),
            Some(Window::Last)
        );
        assert_eq!(window_of("2026-11-14T12:00:00Z", t0, t1, now), None);
        assert_eq!(window_of("2026-11-29T00:00:00Z", t0, t1, now), None);
        assert_eq!(window_of("garbage", t0, t1, now), None);
        Ok(())
    }

    #[test]
    fn repo_tally_counts_each_kind() -> Result<(), String> {
        let now = at("2026-11-28T12:00:00Z")?;
        let t1 = at("2026-11-21T12:00:00Z")?;
        let t0 = at("2026-11-14T12:00:00Z")?;
        let nodes = vec![json!({
            "name": "djcraft",
            "createdAt": "2026-11-25T10:00:00Z",
            "releases": {"nodes": [
                {"tagName": "v0.3.0", "publishedAt": "2026-11-27T10:00:00Z"},
                {"tagName": "v0.2.0", "publishedAt": null, "createdAt": "2026-11-18T10:00:00Z"},
                {"tagName": "v0.1.0", "publishedAt": "2026-10-01T10:00:00Z"}
            ]},
            "stargazers": {"edges": [{"starredAt": "2026-11-27T01:00:00Z"}, {"starredAt": "2026-11-15T01:00:00Z"}]},
            "forks": {"nodes": [{"createdAt": "2026-11-16T01:00:00Z"}]}
        })];
        let t = tally_repos(&nodes, t0, t1, now);
        assert_eq!(
            t.repos_created,
            Counts {
                this_week: 1,
                last_week: 0
            }
        );
        assert_eq!(
            t.releases,
            Counts {
                this_week: 1,
                last_week: 1
            }
        );
        assert_eq!(
            t.stars,
            Counts {
                this_week: 1,
                last_week: 1
            }
        );
        assert_eq!(
            t.forks,
            Counts {
                this_week: 0,
                last_week: 1
            }
        );
        assert_eq!(t.release_rows.len(), 2);
        assert_eq!(t.release_rows[0].tag, "v0.3.0");
        assert!(t.release_rows[0].this_week);
        assert!(t.capped.is_empty());
        Ok(())
    }

    #[test]
    fn repo_commits_merge_and_sort() {
        let this = json!([{"repository": {"name": "b"}, "contributions": {"totalCount": 5}},
                          {"repository": {"name": "a"}, "contributions": {"totalCount": 5}}]);
        let last = json!([{"repository": {"name": "a"}, "contributions": {"totalCount": 9}},
                          {"repository": {"name": "c"}, "contributions": {"totalCount": 2}}]);
        let rows = merge_repo_commits(&this, &last);
        let names: Vec<&str> = rows.iter().map(|r| r.repo.as_str()).collect();
        assert_eq!(names, vec!["a", "b", "c"]);
        assert_eq!((rows[0].this_week, rows[0].last_week), (5, 9));
    }

    #[test]
    fn daily_covers_every_day_and_marks_window() -> Result<(), String> {
        let now = at("2026-11-28T21:00:00Z")?;
        let t1 = at("2026-11-21T21:00:00Z")?;
        let t0 = at("2026-11-14T21:00:00Z")?;
        let cal = json!({"weeks": [{"contributionDays": [
            {"date": "2026-11-14", "contributionCount": 3},
            {"date": "2026-11-22", "contributionCount": 7}
        ]}]});
        let days = daily_from_calendars(&[&cal], t1, t0, now);
        assert_eq!(days.len(), 15);
        assert_eq!(days[0].count, 3);
        assert!(!days[7].this_week);
        assert!(days[8].this_week);
        assert_eq!(days[8].count, 7);
        assert_eq!(days[14].day, "2026-11-28");
        Ok(())
    }

    #[test]
    fn history_replaces_same_day_and_reports_change() {
        let h = merge_history(Vec::new(), "2026-11-22T16:55:41Z", 55);
        let h = merge_history(h, "2026-11-28T09:00:00Z", 56);
        let h = merge_history(h, "2026-11-28T21:12:50Z", 57);
        assert_eq!(h.len(), 2);
        assert_eq!(h[1].followers, 57);
        let a = Activity {
            login: "x".into(),
            generated: "2026-11-28T21:12:50Z".into(),
            this_from: String::new(),
            last_from: String::new(),
            kpis: Vec::new(),
            daily: Vec::new(),
            repos: Vec::new(),
            releases: Vec::new(),
            followers: 57,
            owned_repos: 0,
            followers_history: h,
            notes: Vec::new(),
        };
        assert_eq!(
            a.follower_change(),
            Some((2, "2026-11-22T16:55:41Z".to_string()))
        );
    }
}
