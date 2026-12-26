-- Port zero disables an optional binding. Only active endpoints are exclusive.
CREATE TABLE instance_ports_next (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    instance_id TEXT NOT NULL,
    name TEXT,
    port INTEGER NOT NULL,
    protocol TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (instance_id) REFERENCES instances(id) ON DELETE CASCADE
);

INSERT INTO instance_ports_next (id, instance_id, name, port, protocol, created_at)
SELECT id, instance_id, name, port, protocol, created_at FROM instance_ports;

-- Archived rows retain their original IDs, even when the live table is empty.
UPDATE sqlite_sequence
SET seq = max(seq, coalesce((SELECT seq FROM sqlite_sequence WHERE name = 'instance_ports'), 0))
WHERE name = 'instance_ports_next';

DROP TABLE instance_ports;
ALTER TABLE instance_ports_next RENAME TO instance_ports;
CREATE INDEX idx_instance_ports_instance_id ON instance_ports(instance_id);
CREATE UNIQUE INDEX idx_instance_ports_endpoint ON instance_ports(port, protocol) WHERE port <> 0;

PRAGMA user_version = 8;
