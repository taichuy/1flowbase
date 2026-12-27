-- Local workspace policy, not part of portable application content.
ALTER TABLE applications ADD COLUMN shared boolean NOT NULL DEFAULT false;
CREATE INDEX applications_shared_in_workspace ON applications (workspace_id, id)
    WHERE shared AND lifecycle_state = 'active';
