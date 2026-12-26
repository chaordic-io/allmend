// SPDX-License-Identifier: AGPL-3.0-or-later
//! The cases, each run once per backend.

mod account_admin;
mod accounts;
mod agent_attribution;
mod agent_tokens;
mod health;
mod hosting;
mod isolation;
mod live;
mod mcp;
mod mcp_http;
mod members;
mod oauth;
mod operators;
mod process;
mod replicas;
mod shared_state;
mod storage;
mod sync;
mod telemetry;
mod vault_move;
mod vaults;
mod web;

use crate::CaseFn;

macro_rules! cases {
    ($($path:path),* $(,)?) => {
        vec![$((stringify!($path).replace(' ', ""), (|ctx| Box::pin($path(ctx))) as CaseFn)),*]
    };
}

/// R-3.8.21: the storage quota per account (product owner 2026-12-25).
fn storage_cases() -> Vec<(String, CaseFn)> {
    cases![
        storage::an_account_stores_at_most_its_storage_quota,
        storage::restores_and_transfers_bring_their_bytes,
        storage::racing_uploads_never_pass_the_storage_quota,
        storage::gc_frees_the_storage_of_what_it_deletes,
        storage::gc_counts_a_vault_made_before_the_accounting,
        storage::a_purged_vault_takes_its_bytes,
        storage::an_import_past_the_storage_quota_is_refused,
        storage::storage_never_crosses_vaults,
        storage::an_agent_s_write_past_the_storage_quota_is_the_quota,
        storage::an_upload_racing_a_transfer_counts_towards_the_receiver,
        storage::a_deleted_vault_records_no_blob,
        storage::a_blob_with_the_wrong_hash_counts_nothing,
        storage::an_import_is_checked_again_as_it_is_recorded,
        storage::a_gc_pass_stopped_part_way_is_counted_again,
        storage::a_database_outage_during_gc_is_logged_once,
    ]
}

/// R-3.8.23: the server's operators, handed over or shared, and the accounts and sign-up they
/// manage (product owner 2026-12-25).
fn operator_cases() -> Vec<(String, CaseFn)> {
    cases![
        operators::the_first_account_shares_the_role_and_hands_it_over,
        operators::an_account_made_in_the_first_one_s_second_never_takes_the_role,
        operators::only_an_operator_changes_the_operators,
        operators::operators_stepping_down_together_leave_one,
        operators::an_undecodable_account_id_is_not_found,
        operators::the_store_checks_the_caller_is_still_an_operator,
        operators::an_upgraded_server_keeps_the_operator_it_had,
        account_admin::an_operator_sets_who_may_sign_up,
        account_admin::a_disabled_account_is_refused_until_it_is_enabled,
        account_admin::an_operator_never_disables_or_removes_their_own_account,
        account_admin::operators_disabling_each_other_leave_one,
        account_admin::removing_an_account_takes_its_access_and_keeps_its_history,
        account_admin::only_an_operator_disables_or_removes_accounts,
        account_admin::a_removal_racing_a_new_account_owner_is_refused,
        account_admin::a_disabled_account_s_open_streams_end,
        account_admin::a_disabled_account_s_invites_wait_until_it_is_enabled,
        oauth::oauth_a_disabled_account_s_grant_waits_until_it_is_enabled,
    ]
}

/// docs/proposals/app-sync.md step 15: local agents' attribution (R-3.9.14), and a held
/// agent named beside the device's merge (R-3.4.36, task app-sync/38).
fn attribution_cases() -> Vec<(String, CaseFn)> {
    cases![
        agent_attribution::a_device_vouches_for_its_agents,
        agent_attribution::vouching_grants_no_more_than_the_caller_has,
        agent_attribution::a_retry_is_the_same_push_only_as_the_same_actor,
        agent_attribution::vouching_never_crosses_vaults,
        agent_attribution::a_round_pushes_a_local_agent_s_work_as_the_agent,
        agent_attribution::a_session_s_push_names_members_as_its_coauthors,
        agent_attribution::coauthors_never_cross_vaults,
        agent_attribution::a_round_pushes_a_session_s_write_with_its_coauthors,
        agent_attribution::a_round_leaves_out_a_coauthor_who_is_no_member,
        agent_attribution::a_device_s_merge_names_the_agent_it_carries,
        agent_attribution::a_round_names_a_held_agent_beside_the_device_s_merge,
    ]
}

pub fn all() -> Vec<(String, CaseFn)> {
    let mut all = core();
    // R-3.8.12: deleting, restoring and purging vaults.
    all.extend(cases![
        vaults::the_account_owner_restores_a_deleted_vault_until_its_purge,
        vaults::a_vault_is_restorable_only_within_its_window,
        vaults::deleted_vaults_are_purged_after_30_days,
        vaults::a_restore_never_races_a_purge,
        vaults::a_restore_granted_before_a_purge_restores_nothing,
        vaults::a_failed_purge_is_finished_by_the_next_pass,
        isolation::restoring_a_deleted_vault_stays_in_its_account,
    ]);
    // R-3.3.112: the model an agent states, with and without an MCP session.
    all.extend(cases![
        mcp_http::a_stated_model_stays_in_its_own_session,
        mcp_http::a_stated_model_holds_across_stateless_requests,
        mcp_http::a_request_s_meta_model_wins_for_that_request,
        mcp_http::a_stray_session_header_keeps_a_stateless_model,
        mcp_http::a_session_s_model_is_not_kept_for_stateless_requests,
    ]);
    // R-3.8.16: stopping on SIGTERM or Ctrl-C, and at once on a second signal.
    all.extend(cases![
        process::a_stop_while_starting_is_graceful,
        process::a_second_stop_while_starting_stops_at_once,
        process::a_second_ctrl_c_while_flushing_stops_at_once,
    ]);
    // docs/proposals/app-sync.md step 3: the web app's server side.
    all.extend(cases![
        web::a_cookie_session_reaches_the_device_routes_with_its_header,
        web::a_bearer_token_wins_and_a_cookie_holds_only_device_tokens,
        web::a_cookie_session_stays_in_its_own_vaults,
        web::client_errors_are_logged_once_counted_and_limited,
        web::the_web_app_is_served_beside_the_api,
    ]);
    all.extend(attribution_cases());
    // docs/proposals/app-sync.md step 14: live co-editing (R-3.9.15 to R-3.9.18).
    all.extend(cases![
        live::presence_reaches_members_live_streams_only,
        live::the_relay_reaches_the_note_s_other_editors,
        live::agents_never_join_and_the_web_session_does,
        live::a_closed_stream_ends_the_presence,
        live::live_co_editing_never_crosses_vaults,
        live::live_co_editing_reaches_other_replicas,
        live::a_live_stream_under_another_s_participant_hears_nothing,
        live::a_live_participant_s_presence_ends_with_its_access,
        live::a_presence_not_repeated_expires,
        live::a_stale_stream_on_another_replica_leaves_the_presence,
        live::a_live_sharing_outage_is_logged_once,
    ]);
    // docs/proposals/app-sync.md step 16: stateless replicas (R-3.8.10, R-3.13.9).
    all.extend(cases![
        replicas::two_replicas_behind_a_proxy_lose_nothing,
        replicas::mcp_sessions_are_kept_hashed_and_pruned,
        replicas::shared_rate_limits_decide_as_one_bucket,
        replicas::local_files_are_shared_byte_exact,
        replicas::the_vault_write_lock_holds_across_replicas,
        shared_state::the_gc_pass_prunes_full_buckets_and_old_mcp_sessions,
        shared_state::a_failed_shared_bucket_is_a_logged_failure,
        shared_state::a_dropped_write_lock_is_released_everywhere,
        shared_state::many_vaults_written_at_once_all_finish,
        shared_state::the_server_copy_refuses_a_stuck_lock_and_bounds_history,
        shared_state::local_file_failures_are_logged_once,
        isolation::local_files_stay_in_their_vault,
    ]);
    // docs/proposals/app-sync.md step 12: hosting (R-3.8.20 to R-3.8.22).
    all.extend(cases![
        hosting::info_says_what_the_server_offers,
        hosting::invite_links_and_discovery_carry_the_server,
        hosting::an_account_owns_at_most_its_vault_quota,
        hosting::racing_creations_never_pass_the_vault_quota,
        hosting::a_vault_has_at_most_its_member_quota,
        hosting::an_accept_past_the_member_quota_is_refused,
        hosting::without_hosted_nothing_is_limited,
    ]);
    all.extend(storage_cases());
    all.extend(operator_cases());
    // docs/proposals/app-sync.md step 13: moving a vault with its history (R-3.8.24), and the
    // operator's Server page (R-3.8.23).
    all.extend(cases![
        vault_move::a_vault_moves_to_another_server_with_its_history,
        vault_move::a_session_s_coauthors_and_session_move_with_the_vault,
        vault_move::moving_back_never_names_someone_else_of_this_server,
        vault_move::lost_versions_are_folded_and_a_lost_current_file_is_refused,
        vault_move::a_broken_archive_is_refused_and_leaves_nothing,
        vault_move::export_and_import_are_people_s_within_their_rights,
        vault_move::the_operator_lists_the_accounts,
        vault_move::the_command_line_exports_a_folder_and_imports_it,
        vault_move::an_import_stopped_part_way_is_removed_by_gc,
        vault_move::a_failed_purge_of_a_stopped_import_is_finished_by_the_next_pass,
        vault_move::an_import_coming_back_while_gc_holds_its_row_stops,
        vault_move::an_import_whose_request_goes_away_removes_what_it_made,
        vault_move::imports_run_a_few_at_a_time,
        vault_move::an_import_writes_its_snapshots,
        vault_move::an_import_holds_only_so_much,
        vault_move::an_export_cut_short_is_logged_once_and_refused_on_import,
        vault_move::the_accounts_list_counts_what_is_live,
        vault_move::an_export_up_to_a_revision_stops_there,
    ]);
    all
}

fn core() -> Vec<(String, CaseFn)> {
    cases![
        accounts::first_user_signs_up_then_signup_is_closed,
        accounts::an_invite_lets_its_address_sign_up_where_signup_is_closed,
        accounts::open_signup_normalises_and_keeps_emails_unique,
        accounts::concurrent_first_signups_have_one_winner,
        accounts::login_issues_a_hashed_device_token,
        accounts::wrong_email_and_wrong_password_look_the_same,
        accounts::logout_and_device_revocation,
        accounts::authentication_errors_are_problems_with_trace_ids,
        accounts::bodies_routes_and_methods_are_checked,
        accounts::login_and_signup_are_rate_limited,
        accounts::token_creation_is_rate_limited,
        vaults::create_list_rename_delete,
        vaults::deleted_vaults_disappear_for_everyone,
        members::invite_and_accept,
        members::invite_rules,
        members::invites_expire,
        members::handles_are_unique_per_vault,
        members::roles_and_the_last_owner,
        members::the_last_owner_survives_concurrent_demotions,
        members::the_account_owner_stays_until_a_transfer,
        members::a_demoted_or_removed_owners_invites_are_revoked,
        agent_tokens::create_list_and_revoke,
        agent_tokens::editors_manage_only_their_own_tokens,
        agent_tokens::scope_and_creator_role_bound_an_agent,
        agent_tokens::names_and_scopes_are_validated,
        isolation::no_vault_endpoint_reaches_another_vault,
        isolation::ids_from_another_vault_never_match,
        isolation::repository_calls_are_scoped_by_the_grant,
        isolation::coauthors_are_members_of_the_grant_s_vault_only,
        isolation::repository_refuses_wrong_and_stale_grants,
        isolation::revoking_a_demoted_owner_s_invites_stays_in_its_vault,
        health::probes,
        health::migrations_are_idempotent,
        process::the_binary_migrates_serves_and_stops_gracefully,
        process::the_binary_refuses_an_unusable_store,
        process::the_health_check_command_asks_the_server,
        telemetry::requests_are_traced_and_measured,
        telemetry::gc_passes_are_traced_and_measured,
        sync::push_and_pull,
        sync::agent_tokens_sync_with_their_role,
        sync::sync_permissions,
        sync::blob_uploads_are_checked,
        sync::conflicting_pushes_are_refused_with_their_paths,
        sync::created_paths_follow_the_format_rules,
        sync::replicas_push_concurrently_without_gaps,
        sync::a_failing_store_leaves_nothing_half_done,
        sync::sync_never_crosses_vaults,
        sync::events_announce_new_revisions,
        sync::event_streams_end_once_access_is_lost,
        sync::an_event_stream_ends_when_its_recheck_fails,
        sync::event_streams_end_on_shutdown,
        sync::snapshots_and_verify,
        sync::a_failed_snapshot_does_not_fail_the_push,
        sync::gc_keeps_what_history_needs,
        sync::a_gc_pass_during_a_store_outage_logs_once,
        sync::a_gc_pass_goes_on_past_one_failing_vault,
        sync::retried_pushes_are_committed_once,
        sync::events_reach_other_replicas,
        sync::malformed_requests_are_problems,
        sync::a_stale_cache_never_refuses_a_path,
        sync::a_retry_older_than_the_snapshot_is_recognised_cold,
        sync::a_cold_push_reads_only_the_log_after_the_snapshot,
        sync::a_relay_that_lost_its_connection_says_resync,
        oauth::oauth_metadata,
        oauth::oauth_registration,
        oauth::a_code_replayed_during_its_exchange_issues_no_token,
        oauth::oauth_authorization_code_flow,
        oauth::oauth_refresh_rotation_and_expiry,
        oauth::oauth_any_replaced_refresh_token_revokes_the_grant,
        oauth::oauth_token_names_take_the_next_free_suffix,
        oauth::oauth_rate_limits_use_the_oauth_error_shape,
        oauth::oauth_limits_are_apart_from_login_and_token_create,
        oauth::oauth_authorization_errors,
        oauth::oauth_consent_refuses_forged_vaults,
        oauth::oauth_rows_that_no_longer_matter_are_pruned,
        oauth::concurrent_reuse_leaves_no_working_token,
        oauth::oauth_token_errors,
        oauth::a_double_submitted_consent_is_taken_once,
        mcp::sessions_read_and_write_through_the_store,
        mcp::store_fs_follows_the_fs_contract,
        mcp::sessions_respect_scope_role_and_revocation,
        mcp::mcp_callers_are_agent_tokens,
        mcp::idle_sessions_and_mirrors_are_evicted,
        mcp::a_call_opens_only_the_vault_it_uses,
        oauth::cors_is_limited_to_configured_origins,
        mcp_http::every_tool_works_over_http,
        mcp_http::mcp_sessions_are_claim_instances,
        mcp_http::mcp_completes_only_a_claimed_task,
        mcp_http::viewer_tokens_get_read_only_tools,
        mcp_http::mcp_never_crosses_vaults,
        mcp_http::mcp_requires_a_bearer,
        mcp_http::mcp_refuses_a_disallowed_origin_for_its_origin,
        mcp_http::mcp_answers_a_database_outage_with_503,
        mcp_http::mcp_store_failures_carry_the_request_s_trace_id,
        mcp_http::mcp_list_vaults_store_failures_are_logged_once,
        mcp_http::mcp_list_vaults_reports_an_unreadable_or_missing_config,
        mcp_http::mcp_session_database_failures_are_logged_once,
        mcp_http::a_committed_write_succeeds_when_the_refresh_after_it_fails,
    ]
}
