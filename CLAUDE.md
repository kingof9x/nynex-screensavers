# Notes for Claude

<!-- github-workflow:start (same in all kingof9x repos; edit the template, not here) -->
## GitHub workflow (follow this every time)

Callum tests and merges. You write the code and open the pull request (PR).
He is not a git expert, so keep his side to: open the PR, test the build, merge.

1. **Branch.** Work on a branch named `claude/<short-topic>`. Never commit or push to `main`,
   never force-push, never merge a PR, never delete branches or tags.
2. **One PR per task, opened early.** Push the branch and open the PR straight away, before the
   build finishes. Fill in the PR template (What changed / How to test / What you should see /
   Notes and risks) in plain language. If `gh pr create` fails, use the REST API
   (`gh api repos/kingof9x/nynex-screensavers/pulls -X POST ...`). If you can't open it, give this exact link:
   `https://github.com/kingof9x/nynex-screensavers/compare/main...BRANCH?expand=1`
3. **Keep every PR mergeable.** Don't rebase or force-push a branch that is already pushed;
   bring it up to date by merging `main` into it.
   - Before handing off, merge the latest `main` into the branch and check that GitHub shows the
     PR as mergeable (`gh api repos/kingof9x/nynex-screensavers/pulls/N --jq .mergeable_state` is not `dirty`).
     Fix any conflict first; never hand off a PR that can't be merged.
   - When one of your PRs here is merged, check your other open PRs in this repo straight away and
     update any that now conflict or are out of date. Say which ones need re-testing.
   - Before starting new work, check whether it would change the same parts of the same files as
     one of your open PRs. If so, tell Callum before starting and suggest one of: a separate PR
     updated after the first merges; waiting until the first merges; or adding it to the same PR.
     Don't stack a PR on another unmerged PR's branch (squash merging makes that conflict).
4. **Links for everything the test steps mention.** If a test step says to open, run or download a
   specific file, link it in the PR description (or a comment): a view link and a raw download link,
   pinned to the commit (`https://github.com/kingof9x/nynex-screensavers/blob/<sha>/<path>` and
   `https://github.com/kingof9x/nynex-screensavers/raw/<sha>/<path>`). For anything from outside the repo
   (a tool, driver, firmware, sample file), link its official download page. Put any command to run
   in a code block he can copy. Never write "download X" or "run Y" without the link.
5. **Wait for the test build.** Every PR is built automatically. The top of the PR description
   shows ⏳ Building, then ✅ with direct download links (also posted as a 🧪 Test builds comment).
   Don't tell Callum to test until it shows ✅. If the build fails, fix it before handing off.
6. **Hand off the same way every time.** End with:
   - the PR link
   - the Actions link for the branch: `https://github.com/kingof9x/nynex-screensavers/actions?query=branch%3ABRANCH`
   - the direct download link(s) from the PR (or say it's still building, with the Actions link),
     plus links for any other file the test steps mention (rule 4)
   - 2–5 numbered test steps, ending with what he should see if it works
7. **Releases are Callum's.** He publishes them from Actions → Build and release → Run workflow
   (version box: `next` = last release + 1, a number, or empty for a test build only).
   Don't create releases or tags yourself, and don't bump version numbers for a release.
8. **Shared files.** The Build and release workflow, `.github/workflows/pr-test-builds.yml` and
   `.github/pull_request_template.md` are the same across all his repos. Don't change them unless
   he asks; say so if a task seems to need it.

If anything here can't be done (no push access, the PR can't be opened, the build is red),
say so plainly at once rather than at the end.
<!-- github-workflow:end -->

<!-- rust-fast-loop:start (same in all kingof9x Rust repos) -->
## Rust: fast build loop in agent sessions

Each screensaver is its own Rust project in its own folder (`camo/`, `landscape/`, `media/`): run cargo inside that folder. Keep compiles short while you work:

- Check your work with `cargo check` and `cargo test` (debug builds). Use `cargo clippy` if the CI runs it.
- **Never build with `--release` (or `--profile ci`) in a session.** Release builds are slow on purpose and
  only happen in CI: every PR gets a test build, and Callum makes real releases with Run workflow.
- Build only the crate you changed (`-p <crate>`) when the workspace has several.
- Dev builds use reduced debug info (`[profile.dev] debug = "line-tables-only"` in `Cargo.toml`) to
  compile and link faster. Don't turn it back up unless a debugger session needs it.
- Don't add new dependencies casually: each one adds compile time in every session and CI run.
<!-- rust-fast-loop:end -->

## This repo

The home for all of Callum's screensavers. They are separate programs for now; the plan is one app
for all of them later. A new screensaver gets its own folder, a row in `README.md` and its own jobs
in the Build and release workflow (add them to `build-passed` and `release` too).
`docs/` at the root is the landscape screensaver's website (GitHub Pages serves it from there), so
don't move it. After changing `landscape/src`, rebuild its code page:
`python3 docs/code-page/build.py . docs/code-page/template.html docs/code.html`.

### camo/ (Rusty Camo)

Moved here from the private repo `rusty-camo-wallpaper` (2026-12-27); work on it here from now on.
Read `camo/README.md` and `camo/docs/how-it-works.html` first.

- **Comments are for a Rust beginner.** Callum asked for every file to explain how the code
  works for someone who does not know Rust. Keep that style in new and changed code.
- **The web demo is the reference.** Scene rules live in `crates/camo-core/src/placement.rs`
  and `scene.rs`; comments name the matching JavaScript (`plantOf`, `drift`, ...). The tests
  in `crates/camo-core/tests/matches_demo.rs` compare choices and frames with the demo; when
  the demo changes, refresh `assets/` and the reference with the scripts in `tools/`.
- **Crates:** `camo-core` (engine, no windows), `camo-gpu` (wgpu painter), root crate
  `rusty-camo` (the program). Use `-p camo-core` for engine work, `--workspace` for all tests.
- **Windows-only code** (`src/win32.rs`, `src/install.rs`, parts of `audio.rs`): check it with
  `cargo check --target x86_64-pc-windows-gnu` (`rustup target add` it first). It also runs under
  Wine (start Wine with `env -i` and a few variables, `WGPU_BACKEND=vulkan` or `gl`).
- **Linux system libraries** for a local build: `libpulse-dev libwayland-dev libxkbcommon-dev`.

### media/ (Rusty Media)

Toast's six "Your media" backgrounds as a screensaver (Callum, 2026-12-27). A Rust project of its
own: run cargo inside `media/`.

- The looks (`media/assets/looks/*.glsl`) started as toast-rs's `assets/book/media*.glsl`, and
  `src/video.rs` as its `src/visuals/clip.rs`. At 100% every slider gives Toast's own look; keep it so.
- `rusty-media --still out.png --look pins --picture photo.jpg` draws a frame with no window. The
  tests draw every look this way (Linux needs `mesa-vulkan-drivers` for it).
- Linux system libraries to build: `libpulse-dev libwayland-dev libxkbcommon-dev`. Check Windows with
  `cargo clippy --target x86_64-pc-windows-gnu` (needs `g++-mingw-w64-x86-64`).
