ALTER TABLE announcement_reads ADD COLUMN source_id TEXT;
ALTER TABLE announcement_reads ADD COLUMN source_created_at_us INTEGER;
CREATE UNIQUE INDEX announcement_reads_source_id ON announcement_reads(source_id)
WHERE source_id IS NOT NULL;
