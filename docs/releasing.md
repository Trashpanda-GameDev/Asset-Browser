# Releasing

How a new version gets to the people using the app. [Back to the README](../README.md)

## Making a release

A release goes out when its tag is pushed, or when its commit is pushed to the `release` branch, as in Git Raccoon.
What's new goes in [`CHANGELOG.md`](../CHANGELOG.md) as it's made, under **Unreleased**, written for the people using
the app. To release it, the version and its notes go in a commit on `main`, then the tag or `release` starts it.

### With `npm run deploy`

Merge `dev` into `main`, then on `main` (with [Node.js](https://nodejs.org) 18 or later):

```
git switch main
git pull
npm run deploy
```

That makes the next patch version, 0.2.0 → 0.2.1 (`npm run deploy -- minor` for 0.3.0, `-- major` for 1.0.0, or
`-- 0.4.0` for that one). It shows the version and the notes and asks first (`npm run deploy -- --dry-run` only
shows them). Then `scripts/deploy.mjs`:

1. renames `## Unreleased` in `CHANGELOG.md` to the version and today's date (`## 0.2.1 – 13 Oct 2026`): the
   release's notes, and the app's "What's new";
2. sets the version in `Cargo.toml` and `Cargo.lock` (the release builds with `--locked`, so both need it);
3. commits that as "Release 0.2.1" on `main`, tags it `v0.2.1` and pushes both: the tag starts the release;
4. moves `dev` up to `main` if it has nothing `main` doesn't, so the renamed notes are there too (push it when you
   like). Otherwise merge `main` into `dev` before carrying on, or the next merge conflicts over the renamed
   heading.

It stops before changing anything if it isn't on `main`, there are uncommitted changes, `main` and GitHub's have
both moved on, the tag exists or there are no notes; a `main` that's only behind is brought up to date first, as
`git pull` would. If GitHub turns the push down, `main` is put back as it was.

### By hand

1. On `main`, rename `## Unreleased` in `CHANGELOG.md` to the version and today's date (`## 0.2.6 – 18 Dec 2026`),
   set the version in `Cargo.toml`, run `cargo update --workspace` so `Cargo.lock` has it too, and commit the three
   files.
2. Push the tag, or push the commit to `release`:

   ```
   git tag v0.2.6
   git push origin v0.2.6
   ```

   ```
   git push origin main:release
   ```

   The tag has to match the version in `Cargo.toml`. From `release`, the workflow makes the tag on that commit.

### From a chat with Claude, or anywhere `main` can't be pushed to

A chat with Claude can open and merge pull requests, but not push to `main` or `release`, or push tags. So the
release commit goes in by pull requests:

1. `npm run deploy -- --branch`, on a branch with all of GitHub's `main` (Claude's own, from `dev`): it checks and
   asks the same way (`minor`, `major`, a version and `--dry-run` work too), but makes the release commit on that
   branch and pushes only the branch, with no tag.
2. A pull request from that branch into `main`, merged.
3. A pull request from `main` into `release`, merged: that's a push to `release`, which starts the release, and the
   workflow tags the merge.

The `release` branch has to be there for the last pull request: make it once with `git push origin main:release`
(which releases `main`'s version if it isn't out yet; one that is, fails at the first step and changes nothing).

### Trying it first, and after it

To try a build first, push to `try-release` (`git push origin main:try-release`) or run the workflow by hand
(**Actions**, **Release**, **Run workflow**, on any branch): it tests, builds and packs without publishing, and keeps
the files with the run.

Every way refuses a version that's out already, and a tag that doesn't match `Cargo.toml`. Merge `main` into `dev`
after a release, so the renamed notes are there too. Don't make the release on GitHub's website (**Draft a new
release**): the workflow makes it, and fails if the tag has one already.

## Checks on pull requests

`.github/workflows/ci.yml` runs on every pull request and every push to `main`, on Windows: `cargo fmt --check`,
clippy's lints as errors, and every test, as a release does. On `main` it also makes the build caches the release
workflow reads, and keeps the newest two of each.

## The feedback key

The app's **Feedback** button sends reports as issues in this repository, with a key the release build carries. The
key is never in the repository: the workflow hands the secret `FEEDBACK_TOKEN` to the build (`build.rs` puts it in the
app, scrambled so tools that look for GitHub keys in files don't find it). Anyone who digs it out of the app can do
what the key may do, so it may do very little:

1. On GitHub: your picture, **Settings**, **Developer settings**, **Personal access tokens**, **Fine-grained tokens**,
   **Generate new token**. Resource owner: `Trashpanda-GameDev`; **Only select repositories**: `Asset-Browser`;
   **Repository permissions**: **Issues**, **Read and write** (Metadata, read-only, comes with it). Nothing else.
   Give it an expiry date and note it down, since releases after it can't send.
2. In the repository: **Settings**, **Secrets and variables**, **Actions**, **New repository secret**, named
   `FEEDBACK_TOKEN`, with the token as its value.

The next release carries it. If it's ever misused, delete the token on GitHub: copies out there can't send any more,
and open GitHub's page with the report filled in instead, as builds without a key (your own `cargo build`) always do.
A new token in the secret goes out with the next release.

## The ruleset for `main`

`npm run deploy` pushes straight to `main`, so the ruleset for `main` (**Settings**, **Rules**, **Rulesets**) has to
let that through: either turn off **Require a pull request before merging**, keeping **Restrict deletions** and
**Block force pushes**, or add **Repository admin** to the bypass list as **Always allow** (*For pull requests only*
doesn't cover a push). GitHub then answers the push with "Bypassed rule violations for refs/heads/main", which is
expected. A bypass covers every rule in its ruleset, deletions and force pushes too, so to keep those blocked for you
as well, put them in a second ruleset for `main` with nothing on its bypass list. Since pull requests are checked now
(`ci.yml`), **Require status checks to pass** can ask for "Windows (format, lints and tests)", which the bypass also
lets `npm run deploy` past. Releasing by hand or from a chat needs none of this.

## The workflows

`.github/workflows/release.yml` publishes a release. It runs for a pushed `v*` tag and for pushes to `release` (both
publish) and to `try-release` (which doesn't), and when run by hand. Its first job reads the version in
`Cargo.toml` and fails if a pushed tag doesn't match it, if it's out already, or if its tag is on another commit
without a release. Then it tests on Windows (`cargo fmt`, `clippy` and `test`), the only system the app is made for
at the moment, builds the app, packs it with [Velopack](https://velopack.io) into the setup program, the portable zip
and the update packages (with a smaller delta from the last release), and publishes them as a GitHub release, under
the tag, with the version's notes from `CHANGELOG.md`; from `release`, it makes the tag first, on the commit it
built. A failing test, or a missing section in `CHANGELOG.md`, stops it before anything is published. Run by hand or
from `try-release`, the files are kept with the run.

`.github/workflows/ci.yml` checks pull requests and pushes to `main` (see above). It also makes the build caches: a
run can only use caches made on its own branch or tag, or on `main`, so a release from a tag or `release` couldn't
use one it made itself. On `main`, CI saves the tests' cache and a release build's, under keys the release workflow
reads, only when the dependencies or Rust have changed (the app's version isn't part of a cache's name), and keeps
the newest two of each, deleting the rest: about 6 GB at most of the repository's 10 GB. With a cache, a release
should take about 10 to 15 minutes; without one, 20 to 30. GitHub deletes caches that haven't been used for 7 days, so
a release more than a week after the last push to `main` starts without.

The app id the workflow packs with, `TrashpandaAssetBrowser`, must never change, because installed copies find their
updates by it. Velopack's packer, `vpk`, is installed at the version of the `velopack` crate in `Cargo.lock`; the two
have to match.

## Trying an update before releasing it

With the .NET 8 SDK or later, pack a build twice, as two versions, into one folder:

```
dotnet tool install -g vpk --version 1.2.161
cargo build --release
mkdir target\publish
copy target\release\asset_browser.exe target\publish\
vpk pack -u AssetBrowserTest -v 0.1.0 -p target\publish -e asset_browser.exe -r win-x64 -o target\velopack
```

Unzip `target\velopack\AssetBrowserTest-win-Portable.zip` somewhere and run the `vpk pack` line again with `-v 0.1.1`.
Then start the unzipped copy with `ASSET_BROWSER_UPDATE_FEED` set to that folder, from PowerShell in the repository:

```
$env:ASSET_BROWSER_UPDATE_FEED = "$PWD\target\velopack"
& "<where you unzipped it>\AssetBrowserTest.exe"
```

It looks there instead of on GitHub, finds 0.1.1 and updates to it. The test id keeps it apart from a real install. A
copy built with `cargo build` doesn't update itself.
