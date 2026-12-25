CREATE TABLE community_presence (
  browser_id TEXT PRIMARY KEY,
  last_seen INTEGER NOT NULL
);

CREATE INDEX community_presence_last_seen_idx ON community_presence (last_seen);

CREATE TABLE community_votes (
  feature_id TEXT NOT NULL,
  voter_hash TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (feature_id, voter_hash)
) WITHOUT ROWID;
