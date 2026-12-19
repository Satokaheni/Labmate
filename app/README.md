# Labmate app

A desktop window for Labmate's harness. The app runs the harness in its own
process and shows each run as it happens.

## Layout

- `src-tauri/`: the Tauri 2 shell (its own Cargo workspace). It uses the harness
  crates at `../../harness/crates/`.
- `ui/`: the React and Vite front end. Tauri loads its build from `ui/dist`.

## Commands

Run these from `app/ui`:

- `npm run tauri dev`: open the app with hot reload.
- `npm run tauri build -- --no-bundle`: a release build, without an installer.

From any folder, `app/check.sh` runs every check and stops at the first failure.

## Rules

- Colours live only in `ui/src/styles/tokens.css`.
- Only `ui/src/api/tauri.ts` imports `@tauri-apps/*`.
- No source file is over 350 lines.
- Versions are exact. `package-lock.json` and `Cargo.lock` are committed.
