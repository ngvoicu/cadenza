//! What the program knows of Git.

use std::fs;
use std::path::Path;

use cadenza_core::text;

/// The Git branch that is checked out in `cwd`. It is read, and not asked of Git: a process started
/// while the agent is may leave its pipe to the agent on macOS, and would be waited for with it.
pub fn branch(cwd: &Path) -> Option<String> {
    let git = cwd.ancestors().map(|folder| folder.join(".git")).find(|git| git.exists())?;
    // In a worktree it is a file that says where the folder is.
    let folder = match fs::read_to_string(&git) {
        Ok(place) => git.parent()?.join(place.strip_prefix("gitdir:")?.trim()),
        Err(_) => git,
    };
    let head = fs::read_to_string(folder.join("HEAD")).ok()?;
    let branch = text::line(head.strip_prefix("ref: refs/heads/")?);
    // Git writes this one where it keeps the branch elsewhere.
    (branch != ".invalid").then_some(branch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_branch_is_found_from_within_a_repository_and_a_worktree() {
        let root = std::env::temp_dir().join(format!("cadenza-git-{}", std::process::id()));
        for (path, content) in [
            ("repo/.git/HEAD", "ref: refs/heads/feature/x\n"),
            ("repo/.git/worktrees/w/HEAD", "ref: refs/heads/other\n"),
            ("repo/src/main.rs", ""),
            ("w/.git", "gitdir: ../repo/.git/worktrees/w\n"),
            ("detached/.git/HEAD", "64c0efd6\n"),
        ] {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        let found = ["repo/src", "w", "detached"].map(|folder| branch(&root.join(folder)));
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(found, [Some("feature/x".to_owned()), Some("other".to_owned()), None]);
    }
}
