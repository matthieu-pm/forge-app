-- FOR-31 coverage for tables added after 0040. Expand-only: it adds the same
-- BEFORE UPDATE guard to each, locking the primary key, owning scope and stable
-- parent links. Columns the application legitimately changes stay unlocked,
-- such as saved_views.team_id and loop_runs.thread_id. Deletes still work, and
-- so do FK actions: document_revisions.author_id stays unlocked because its
-- ON DELETE SET NULL is an UPDATE that the guard would otherwise reject.
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.account_preferences FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('user_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.background_job_recoveries FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('request_id','job_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.background_job_steps FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('job_id','key');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.background_jobs FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id','kind','scope','identity','input_hash');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.document_revisions FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id','workspace_id','document_id','revision');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.file_upload_intents FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id','workspace_id','user_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.inbox_activation FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('consumer');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.inbox_activity FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('workspace_id','user_id','issue_id','command_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.inbox_deliveries FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('event_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.legacy_import_aliases FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id','workspace_id','team_id','kind','legacy_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.legacy_imports FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id','workspace_id','user_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.loop_artifact_intents FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id','workspace_id','loop_run_id','agent_run_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.loop_events FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id','workspace_id','team_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.loop_revisions FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id','workspace_id','loop_id','revision','author_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.loop_runs FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id','workspace_id','loop_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.personal_preference_import_content FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('import_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.personal_preference_imports FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id','user_id','workspace_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.recovery_events FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id','sequence','operation_id','table_name','row_key');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.recovery_journal_state FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.recovery_operations FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.saved_view_favorites FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id','workspace_id','view_id','user_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.saved_views FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id','workspace_id','owner_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.team_loops FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('id','workspace_id','team_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.team_resource_boards FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('team_id','workspace_id');
--> statement-breakpoint
CREATE TRIGGER forge_immutable_identity BEFORE UPDATE ON public.workspace_preferences FOR EACH ROW EXECUTE FUNCTION public.forge_immutable_identity('user_id','workspace_id');
