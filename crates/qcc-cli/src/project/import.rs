//! `qcc project import`: projects of the folders the user worked in with their agents.

use std::collections::BTreeSet;
use std::io::{IsTerminal as _, Write as _};

use anyhow::{Context as _, bail};
use qcc_client::Client;
use qcc_client::protocol::methods::{
    Empty, FoundFolder, ProjectDiscover, ProjectDiscoverResult, ProjectImport, ProjectImportFolder,
    ProjectImportParams,
};

use crate::{out, print_json};

pub(super) async fn run(
    client: &Client,
    folders: Vec<String>,
    all: bool,
    recent: bool,
    json: bool,
) -> anyhow::Result<()> {
    if !folders.is_empty() {
        let chosen =
            folders.into_iter().map(|path| ProjectImportFolder { path, name: None }).collect();
        return import(client, chosen, json).await;
    }
    let found = client.call::<ProjectDiscover>(Empty {}).await?;
    // Only what is in no project yet can be chosen.
    let offered: Vec<&FoundFolder> =
        found.folders.iter().filter(|folder| folder.project.is_none()).collect();
    let ask = !json && std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let chosen = if all {
        offered.clone()
    } else if recent {
        offered.iter().copied().filter(|folder| folder.recent).collect()
    } else {
        if json {
            return print_json(&found);
        }
        list(&found, &offered);
        if offered.is_empty() {
            return Ok(());
        }
        if !ask {
            out("\nImport with `qcc project import --recent`, `--all`, or name the folders.");
            return Ok(());
        }
        print!("\nImport which? Numbers (1 3-5), `recent`, `all`, or nothing to cancel: ");
        std::io::stdout().flush()?;
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).context("cannot read the choice")?;
        choose(&line, &offered)?
    };
    if (all || recent) && !json {
        for error in &found.errors {
            eprintln!("warning: {}: {}", error.provider, error.message);
        }
    }
    let chosen = chosen
        .into_iter()
        .map(|folder| ProjectImportFolder {
            path: folder.path.clone(),
            name: Some(folder.name.clone()),
        })
        .collect();
    import(client, chosen, json).await
}

async fn import(
    client: &Client,
    folders: Vec<ProjectImportFolder>,
    json: bool,
) -> anyhow::Result<()> {
    let result = client.call::<ProjectImport>(ProjectImportParams { folders }).await?;
    if json {
        return print_json(&result);
    }
    if result.projects.is_empty() {
        out("Nothing to import.");
    }
    for project in &result.projects {
        out(format!("{}  {}  {}", project.id, project.name, project.folders.join(", ")));
    }
    Ok(())
}

fn list(found: &ProjectDiscoverResult, offered: &[&FoundFolder]) {
    for error in &found.errors {
        eprintln!("warning: {}: {}", error.provider, error.message);
    }
    if found.folders.is_empty() {
        out("No folders found: no installed agent remembers one that still exists.");
        return;
    }
    let digits = offered.len().to_string().len();
    for (index, folder) in offered.iter().enumerate() {
        out(format!("{:>digits$}  {}  {}", index + 1, folder.name, folder.path));
        out(format!("{:digits$}  {}", "", told(folder)));
    }
    let added: Vec<_> = found.folders.iter().filter(|folder| folder.project.is_some()).collect();
    if !added.is_empty() {
        out(format!("Already in a project: {}", added.len()));
        for folder in added {
            out(format!("  {}", folder.path));
        }
    }
}

fn told(folder: &FoundFolder) -> String {
    let agents: Vec<_> = folder.providers.iter().map(|provider| provider.as_str()).collect();
    let mut line = agents.join(", ");
    if let Some(at) = folder.last_used.and_then(date) {
        line.push_str(&format!(" · last used {at}"));
    }
    match folder.sessions {
        Some(1) => line.push_str(" · 1 session"),
        Some(count) => line.push_str(&format!(" · {count} sessions")),
        None => {}
    }
    line
}

fn date(ms: u64) -> Option<String> {
    let at = jiff::Timestamp::from_millisecond(ms.cast_signed()).ok()?;
    Some(at.to_zoned(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d").to_string())
}

/// The folders a line of numbers, ranges and words names, in the order they are listed.
fn choose<'a>(line: &str, offered: &[&'a FoundFolder]) -> anyhow::Result<Vec<&'a FoundFolder>> {
    let mut chosen = BTreeSet::new();
    let number = |text: &str| match text.parse::<usize>() {
        Ok(n) if (1..=offered.len()).contains(&n) => Ok(n - 1),
        _ => bail!("{text:?} is not a number from 1 to {}", offered.len()),
    };
    for word in line.split([' ', ',', '\t', '\n', '\r']).filter(|word| !word.is_empty()) {
        match word {
            "all" => chosen.extend(0..offered.len()),
            "recent" => chosen.extend((0..offered.len()).filter(|&i| offered[i].recent)),
            _ => match word.split_once('-') {
                Some((from, to)) => chosen.extend(number(from)?..=number(to)?),
                None => {
                    chosen.insert(number(word)?);
                }
            },
        }
    }
    Ok(chosen.into_iter().map(|index| offered[index]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_numbers_ranges_and_words() {
        let folders: Vec<FoundFolder> = (1..=5)
            .map(|n| FoundFolder {
                path: format!("/{n}"),
                name: n.to_string(),
                providers: Vec::new(),
                last_used: None,
                sessions: None,
                recent: n == 4,
                project: None,
            })
            .collect();
        let offered: Vec<_> = folders.iter().collect();
        let chosen = |line: &str| {
            choose(line, &offered)
                .map(|chosen| chosen.iter().map(|f| f.name.clone()).collect::<String>())
        };
        assert_eq!(chosen("2-3, 1 2\n").unwrap(), "123");
        assert_eq!(chosen("recent 5").unwrap(), "45");
        assert_eq!(chosen("all").unwrap(), "12345");
        assert_eq!(chosen("\n").unwrap(), "");
        assert!(chosen("6").is_err());
        assert!(chosen("0").is_err());
        assert!(chosen("x").is_err());
    }
}
