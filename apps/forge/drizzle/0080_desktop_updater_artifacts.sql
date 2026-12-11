-- Tauri updater bundles (a signed Forge.app tarball per architecture) join the
-- Electron dmg/zip artifacts. Expand-only: existing rows and readers are unchanged.
ALTER TABLE "desktop_release_artifacts" DROP CONSTRAINT "desktop_release_artifacts_kind_check";--> statement-breakpoint
ALTER TABLE "desktop_release_artifacts" ADD COLUMN "updater_signature" text;--> statement-breakpoint
ALTER TABLE "desktop_release_artifacts" ADD CONSTRAINT "desktop_release_artifacts_kind_check" CHECK ("desktop_release_artifacts"."kind" in ('dmg', 'zip', 'tar.gz'));--> statement-breakpoint
ALTER TABLE "desktop_release_artifacts" ADD CONSTRAINT "desktop_release_artifacts_updater_signature_check" CHECK (("desktop_release_artifacts"."kind" = 'tar.gz') = ("desktop_release_artifacts"."updater_signature" is not null));
