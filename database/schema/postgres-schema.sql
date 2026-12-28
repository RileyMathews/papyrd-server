-- Papyrd 1.2.0 schema, including its recorded Laravel migrations.
-- Load atomically so a failed bootstrap leaves the existing app tables untouched.
BEGIN;

CREATE EXTENSION IF NOT EXISTS pgcrypto;

CREATE TYPE permission AS ENUM (
    'user.permissions.edit',
    'publication.upload',
    'publication.delete',
    'user.invites.create'
);

CREATE TABLE users (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    username text NOT NULL,
    normalized_username text NOT NULL UNIQUE,
    password_hash text NOT NULL,
    created_at timestamptz(6) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamptz(6) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    kosync_userkey_hash text,
    session_version uuid
);

CREATE TABLE publications (
    id uuid PRIMARY KEY,
    source_identifier text NOT NULL UNIQUE,
    title text NOT NULL,
    sort_title text,
    description text,
    language_code text,
    publisher text,
    published_on date,
    created_at timestamptz(6) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamptz(6) NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE INDEX publications_sort_title_idx ON publications (sort_title);
CREATE INDEX publications_created_at_idx ON publications (created_at);
CREATE INDEX publications_updated_at_idx ON publications (updated_at);

CREATE TABLE contributors (
    id uuid PRIMARY KEY,
    name text NOT NULL,
    sort_name text,
    created_at timestamptz(6) NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE publication_contributors (
    publication_id uuid NOT NULL REFERENCES publications (id) ON DELETE CASCADE,
    contributor_id uuid NOT NULL REFERENCES contributors (id) ON DELETE CASCADE,
    role text NOT NULL,
    "position" integer,
    PRIMARY KEY (publication_id, contributor_id, role)
);
CREATE INDEX publication_contributors_publication_id_idx ON publication_contributors (publication_id);
CREATE INDEX publication_contributors_contributor_id_idx ON publication_contributors (contributor_id);

CREATE TABLE assets (
    id uuid PRIMARY KEY,
    publication_id uuid NOT NULL REFERENCES publications (id) ON DELETE CASCADE,
    kind text NOT NULL,
    storage_path text NOT NULL,
    media_type text NOT NULL,
    byte_size bigint,
    partial_md5 text,
    width integer,
    height integer,
    original_filename text,
    created_at timestamptz(6) NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE INDEX assets_publication_id_idx ON assets (publication_id);
CREATE INDEX assets_kind_idx ON assets (kind);
CREATE INDEX assets_partial_md5_idx ON assets (partial_md5);

CREATE TABLE reading_progress (
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    document text NOT NULL,
    progress text NOT NULL,
    percentage double precision NOT NULL,
    device text NOT NULL,
    device_id text,
    updated_at timestamptz(6) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (user_id, document)
);
CREATE INDEX reading_progress_updated_at_idx ON reading_progress (updated_at);

CREATE TABLE user_permissions (
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    permission permission NOT NULL,
    granted_at timestamptz NOT NULL DEFAULT now(),
    granted_by_user_id uuid REFERENCES users (id) ON DELETE SET NULL,
    PRIMARY KEY (user_id, permission)
);
CREATE INDEX user_permissions_permission_idx ON user_permissions (permission);
CREATE INDEX user_permissions_granted_by_user_id_idx ON user_permissions (granted_by_user_id);

CREATE TABLE signup_invites (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    invite_key text NOT NULL UNIQUE,
    note text,
    created_by_user_id uuid REFERENCES users (id) ON DELETE SET NULL,
    created_at timestamptz(6) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    expires_at timestamptz(6) NOT NULL,
    revoked_at timestamptz(6),
    used_at timestamptz(6),
    used_by_user_id uuid REFERENCES users (id) ON DELETE SET NULL,
    CONSTRAINT signup_invites_note_not_blank CHECK (note IS NULL OR length(btrim(note)) > 0)
);
CREATE INDEX signup_invites_created_by_user_id_idx ON signup_invites (created_by_user_id);
CREATE INDEX signup_invites_used_by_user_id_idx ON signup_invites (used_by_user_id);
CREATE INDEX signup_invites_open_idx ON signup_invites (expires_at, created_at)
    WHERE revoked_at IS NULL AND used_at IS NULL;

CREATE TABLE migrations (
    id serial PRIMARY KEY,
    migration varchar(255) NOT NULL,
    batch integer NOT NULL
);
INSERT INTO migrations (migration, batch) VALUES
    ('2026_05_21_120100_baseline', 1),
    ('2026_12_21_000000_add_user_session_version', 1);

COMMIT;
