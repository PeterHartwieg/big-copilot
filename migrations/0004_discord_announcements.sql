CREATE TABLE discord_announced (
  key TEXT PRIMARY KEY,
  announced_at INTEGER NOT NULL
) WITHOUT ROWID;
CREATE TABLE discord_announcer_state (
  id INTEGER PRIMARY KEY CHECK(id = 1),
  lease_until INTEGER NOT NULL DEFAULT 0,
  baselined_at INTEGER,
  pending_key TEXT,
  pending_payload TEXT,
  last_message_id TEXT
);
