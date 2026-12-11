//! What the Skills page reads and writes through pi's place (here or on an SSH host): the
//! shell scripts that find skills and pi's trust store, and the parsing of what they print.

use super::*;

/// Finds project skills (`.pi/skills` in the folder, `.agents/skills` in it and its parents up
/// to the repository root) and whether the folder has resources that need trust. Prints
/// NUL-separated records: `CWD <canonical folder>`, `TRUSTRES` (once or more), and
/// `SKILL <path> <first 4 kB>`. `$1` is the folder, `$2` the home folder.
pub(super) const PROJECT_SCAN: &str = r#"cd -- "$1" 2>/dev/null || exit 0
d=$(pwd -P)
printf 'CWD\000%s\000' "$d"
h=$(cd -- "$2" 2>/dev/null && pwd -P)
for e in settings.json mcp.json extensions skills prompts themes SYSTEM.md APPEND_SYSTEM.md; do
  if [ -e "$d/.pi/$e" ]; then printf 'TRUSTRES\000'; break; fi
done
skills() {
  find "$1" -name node_modules -prune -o -name '.?*' -prune -o -type f -name SKILL.md -print 2>/dev/null |
  while IFS= read -r f; do printf 'SKILL\000%s\000' "$f"; head -c 4096 "$f"; printf '\000'; done
}
[ -d "$d/.pi/skills" ] && skills "$d/.pi/skills"
top=$(git -C "$d" rev-parse --show-toplevel 2>/dev/null)
c=$d
while :; do
  if [ -d "$c/.agents/skills" ] && [ "$c/.agents/skills" != "$h/.agents/skills" ]; then
    printf 'TRUSTRES\000'
    skills "$c/.agents/skills"
  fi
  [ "$c" = "$top" ] && break
  p=$(dirname -- "$c"); [ "$p" = "$c" ] && break; c=$p
done
exit 0"#;

/// Finds the skills in the libraries: `$1` and `$2` are the folders of the user's own, the rest
/// are projects (`.pi/skills` and `.agents/skills` in each). Prints NUL-separated records:
/// `SKILL <project, or nothing> <path> <first 4 kB>`.
const LIBRARY_SCAN: &str = r#"skills() {
  [ -d "$2" ] || return
  find "$2" -name node_modules -prune -o -name '.?*' -prune -o -type f -name SKILL.md -print 2>/dev/null |
  while IFS= read -r f; do printf 'SKILL\000%s\000%s\000' "$1" "$f"; head -c 4096 "$f"; printf '\000'; done
}
own=$2
skills '' "$1"; skills '' "$2"; shift 2
for p in "$@"; do
  d=$(cd -- "$p" 2>/dev/null && pwd -P) || continue
  skills "$d" "$d/.pi/skills"
  [ "$d/.agents/skills" = "$own" ] || skills "$d" "$d/.agents/skills"
done
exit 0"#;

/// Prints the first 4 kB of each file in `$@`, and a NUL after each (also a missing one).
const READ_HEADS: &str = r#"for f in "$@"; do head -c 4096 "$f" 2>/dev/null; printf '\000'; done"#;

/// Writes stdin to `$1/trust.json` under pi's lock (the `trust.json.lock` folder that pi's
/// proper-lockfile uses).
const TRUST_WRITE: &str = r#"f=$1/trust.json; l=$f.lock; i=0
mkdir -p -- "$1" || exit 1
while ! mkdir "$l" 2>/dev/null; do
  i=$((i + 1))
  [ "$i" -gt 50 ] && { echo "trust.json is locked by another pi process" >&2; exit 1; }
  sleep 0.1
done
trap 'rmdir "$l"' EXIT
cat > "$f.pistachio-tmp" && mv -- "$f.pistachio-tmp" "$f""#;

/// A skill found in a library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) project: Option<String>,
    pub(super) path: String,
    pub(super) front: FrontMatter,
}

impl Found {
    pub(super) fn name(&self) -> String {
        name_of(&self.path, &self.front)
    }
}

/// What the folder scan found.
#[derive(Debug, Clone, Default)]
pub(super) struct ProjectScan {
    pub(super) cwd: String,
    pub(super) needs_trust: bool,
    pub(super) trust: Option<Trust>,
    pub(super) skills: Vec<(String, FrontMatter)>,
}

/// Scans `cwd` (see [`PROJECT_SCAN`]) and reads pi's trust store and default.
pub(super) fn scan_project(place: &PiPlace, cwd: &str) -> Result<ProjectScan, String> {
    let home = place.home();
    let stdout = place.run_script(PROJECT_SCAN, &[cwd, &home], None)?;
    let mut scan = parse_scan(&stdout);
    if scan.cwd.is_empty() {
        cwd.clone_into(&mut scan.cwd);
    }
    let store = place
        .read(&place.agent_path("trust.json"))?
        .map(|text| trust::parse_store(&text).map_err(|error| error.to_string()))
        .transpose()?
        .unwrap_or_default();
    let default = place
        .read(&place.agent_path("settings.json"))?
        .and_then(|text| trust::default_project_trust(&text));
    scan.trust = Some(trust::trust_of(&store, &scan.cwd, default.as_deref()));
    Ok(scan)
}

pub(super) fn name_of(path: &str, front: &FrontMatter) -> String {
    let folder = (path.trim_end_matches("/SKILL.md").rsplit('/').next()).unwrap_or_default();
    front.name.clone().unwrap_or_else(|| folder.to_owned())
}

/// The skills in the user's own library and in `projects` (see [`LIBRARY_SCAN`]).
pub(super) fn find_skills(
    place: &PiPlace,
    home: Option<&str>,
    projects: &[String],
) -> Result<Vec<Found>, String> {
    let agents = home.map_or_else(String::new, |home| format!("{home}/.agents/skills"));
    let own = place.agent_path("skills");
    let args: Vec<&str> = [own.as_str(), agents.as_str()]
        .into_iter()
        .chain(projects.iter().map(String::as_str))
        .collect();
    Ok(parse_found(&place.run_script(LIBRARY_SCAN, &args, None)?))
}

fn parse_found(stdout: &[u8]) -> Vec<Found> {
    let fields: Vec<String> = stdout
        .split(|&byte| byte == 0)
        .map(|field| String::from_utf8_lossy(field).into_owned())
        .collect();
    let mut found: Vec<Found> = Vec::new();
    for [kind, project, path, head] in fields.as_chunks::<4>().0 {
        if kind == "SKILL" && !found.iter().any(|known| known.path == *path) {
            found.push(Found {
                project: Some(project.clone()).filter(|project| !project.is_empty()),
                path: path.clone(),
                front: skills::parse_front_matter(head),
            });
        }
    }
    found
}

/// Which of the skill files at `paths` pi only loads on request.
pub(super) fn only_on_request(
    place: &PiPlace,
    paths: Vec<String>,
) -> Result<HashSet<String>, String> {
    if paths.is_empty() {
        return Ok(HashSet::new());
    }
    let args: Vec<&str> = paths.iter().map(String::as_str).collect();
    let stdout = place.run_script(READ_HEADS, &args, None)?;
    let heads = stdout.split(|&byte| byte == 0);
    Ok((paths.into_iter().zip(heads))
        .filter(|(_, head)| {
            skills::parse_front_matter(&String::from_utf8_lossy(head)).only_on_request
        })
        .map(|(path, _)| path)
        .collect())
}

pub(super) fn parse_scan(stdout: &[u8]) -> ProjectScan {
    let fields: Vec<String> = stdout
        .split(|&byte| byte == 0)
        .map(|field| String::from_utf8_lossy(field).into_owned())
        .collect();
    let mut scan = ProjectScan::default();
    let mut index = 0;
    while index < fields.len() {
        match fields[index].as_str() {
            "CWD" if index + 1 < fields.len() => {
                scan.cwd.clone_from(&fields[index + 1]);
                index += 2;
            }
            "TRUSTRES" => {
                scan.needs_trust = true;
                index += 1;
            }
            "SKILL" if index + 2 < fields.len() => {
                let path = fields[index + 1].clone();
                if !scan.skills.iter().any(|(known, _)| *known == path) {
                    scan.skills
                        .push((path, skills::parse_front_matter(&fields[index + 2])));
                }
                index += 3;
            }
            _ => index += 1,
        }
    }
    scan
}

/// Saves `decision` for `folder` in pi's `trust.json` (read, changed, written under pi's lock).
pub(super) fn write_trust(
    place: &PiPlace,
    folder: &str,
    decision: Option<bool>,
) -> Result<(), String> {
    let store = place
        .read(&place.agent_path("trust.json"))?
        .map(|text| trust::parse_store(&text).map_err(|error| error.to_string()))
        .transpose()?
        .unwrap_or_default();
    let text = trust::set_trust(&store, folder, decision);
    let agent = place.agent_path("");
    place
        .run_script(
            TRUST_WRITE,
            &[agent.trim_end_matches('/')],
            Some(text.into_bytes()),
        )
        .map(drop)
}
