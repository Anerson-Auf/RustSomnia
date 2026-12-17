# Windows recovery

The first successful autosave migrates the previous desktop snapshot. The application stores an encrypted index, one encrypted record per draft and one per history entry. Changing window layout or switching tabs can reuse existing entries. Editing a draft replaces only its payload and the index. All changes commit together in SQLite.

After migration, older builds cannot restore the new session format. Save important drafts as requests before downgrading. Saved collections use their existing format.

Disabling draft recovery excludes drafts from subsequent snapshots, including drafts in inactive workspaces. Clearing history removes its payloads on the next successful checkpoint. If recovery fails, the app reports the error and keeps the previous committed state.
