#requires -Version 5.1

<#
.SYNOPSIS
Runs the local runtime and launcher checks without packaging or launching the game.
.DESCRIPTION
Runtime and Full check v0.7.2 cache compatibility after the CLI build. Source
checks always run. Use the release DXC for the 184-file shader comparison.
VODKA_SHADER_REPLACE_DIR selects a staged package instead of the default paths.
.PARAMETER Scope
Runtime runs the core library and CLI tests. Launcher builds the UI and tests
the Tauri workspace. Full (the default) runs both.
.EXAMPLE
.\scripts\check.ps1 -Scope Runtime
.EXAMPLE
.\scripts\check.ps1 -Scope Launcher
#>
[CmdletBinding()]
param(
    [ValidateSet('Runtime', 'Launcher', 'Full')]
    [string]$Scope = 'Full',
    [switch]$HostedRunner
)

$ErrorActionPreference = 'Stop'

function Invoke-Check([string]$Program, [string[]]$Arguments) {
    Write-Host "[$PWD] $Program $($Arguments -join ' ')"
    # Windows PowerShell treats redirected native progress on stderr as errors.
    # Clear the previous status so a process that fails to start cannot pass.
    $ErrorActionPreference = 'Continue'
    $global:LASTEXITCODE = $null
    & $Program @Arguments
    if ($null -eq $global:LASTEXITCODE) { throw "Could not run $Program." }
    if ($global:LASTEXITCODE -ne 0) {
        throw "$Program $($Arguments -join ' ') failed with exit code $global:LASTEXITCODE."
    }
}

$repo = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..')).FullName
$cargo = (Get-Command cargo -CommandType Application | Select-Object -First 1).Source
Push-Location -LiteralPath $repo
try {
    if ($Scope -ne 'Launcher') {
        Invoke-Check $cargo @(
            'test', '--locked', '--lib',
            '-p', 'larp-core', '-p', 'larp-loader', '-p', 'larp-pipeline', '-p', 'larp-formats',
            '-p', 'larp-deflate', '-p', 'larp-opus',
            '-p', 'larp-shader', '-p', 'larp-hle', '-p', 'larp-game', '-p', 'larp-ultrawide'
        )
        # GPU tests share process-global device state. Serialize and expose child diagnostics.
        $gpuArgs = @('test', '--locked', '--lib', '-p', 'larp-gpu', '--', '--test-threads=1', '--nocapture')
        if ($HostedRunner) {
            # Standard hosted Windows runners do not provide a qualified gameplay GPU.
            # Keep CPU and shader checks mandatory; defer only device-backed fixtures.
            # The default local Runtime scope still executes the complete suite.
            $deviceTests = @(
                'resource::idle::tests::default_off_skips_stamps',
                'resource::idle::tests::only_noted_idle_copies_lower_and_next_use_raises_once',
                'resource::placed_unmap_tests::last_anchor_detaches_views_and_tick_reaps_after_copy_release',
                'rr::tests::gather_clears_stale_gap_even_when_rr_is_off',
                'rrraw::distance::tests::',
                'rrraw::energy::tests::',
                'rrraw_finish_reports_serial_when_the_list_drops_after_signal_hooks',
                'rrraw_every_completed_readback_is_reported_once_with_its_serial_and_verdict',
                'rrraw_readback_errors_keep_the_serial',
                'rrraw_present_prunes_routes_past_eight_frames',
                'rrraw_drawn_routes_use_viewport_and_choose_the_latest_compatible_note',
                'rrraw_hit_route_matches_depth_size_frame_and_jitter_and_counts_stale_stamp',
                'rrraw_indirect_predicate_skips_zero_gpu_counts_and_reports_nonzero',
                'rrraw_indirect_counts_a_dispatch_only_with_groups_in_all_three_dimensions',
                'a_slot_is_one_dispatchs_until_its_list_has_run_or_was_thrown_away',
                'a_compute_trace_of_the_cards_own_count_is_neither_copied_nor_stamped',
                'rrraw::layers::tests::',
                'rrraw_resolve_output_takes_what_the_program_writes_and_refuses_views_and_counters',
                'a_layout_comes_from_the_list_and_its_program_never_from_another_list',
                'rrraw_gpu_water_bias_uses_a_dedicated_snapshot',
                'a_texture_read_through_bindings_that_disagree_needs_a_barrier_of_the_list',
                'a_copy_behind_a_count_of_zero_leaves_its_target_and_is_not_counted',
                'own_layer_outputs_record_water_and_alpha_successes',
                'rrraw_glass_attenuates_room_albedo_at_two_roughnesses',
                'rrraw_glass_preserves_room_albedo_without_a_pane',
                'rrraw_glass_roughness_reads_five_bits_above_the_low_x_normal',
                'rrraw_record_chain_layers_water_then_glass_and_keeps_other_pixels',
                'rrraw_record_chain_refuses_each_late_plan_before_recording',
                'rrraw_camera_motion_reprojects_reflector_and_keeps_rough_primary_motion',
                'a_clear_that_was_never_sent_leaves_no_older_frame_behind_a_skipped_copy',
                'a_surface_counts_only_from_a_list_that_is_sent_ahead_of_the_evaluate',
                'rrraw_only_a_lone_spark_forgets_the_frames_before_and_the_picture_is_clean',
                'rrraw_snapshots_outlive_the_title_surface_and_are_empty_behind_a_skipped_program',
                'rrraw_surfaces_bias_reads_the_frame_word_or_keeps_the_card_slice',
                'rrraw_surfaces_bracket_enters_unordered_access_and_restores_the_exact_layout',
                'rrraw_surfaces_layers_bracket_only_the_title_texture_left_in_unordered_access',
                'rrraw_surfaces_layers_drop_a_bad_layer_and_mismatched_owners_without_failing',
                'what_was_written_through_an_alias_is_no_surface',
                'rrraw_water_guide_keeps_occluded_pixels_and_decodes_x_from_the_low_12_bits_like_the_gbuffer_and_glass',
                'rrraw_water_roughness_masks_six_bits_and_adds_the_card_bias_at_0x264',
                'rrraw::guides::surfaces::tests::a_list_the_title_called_for_first_is_ahead_whichever_is_translated_first',
                'rrraw::guides::surfaces::tests::rrraw_an_evaluate_recorded_early_reads_the_frame_before_and_no_older',
                'rrraw::tests::an_input_is_the_first_subresource_and_nothing_that_was_written_through_an_alias',
                'texevents::arena_tests::failed_arena_creation_rechecks_space_and_permission_once'
            )
            foreach ($test in $deviceTests) {
                Write-Warning "HARDWARE UNVERIFIED (run locally): $test"
                $gpuArgs += @('--skip', $test)
            }
        }
        Invoke-Check $cargo $gpuArgs
        Invoke-Check $cargo @('test', '--locked', '-p', 'larp')

        # The CLI build normally populates target/shader-replace. Skip only
        # absent outputs, never a partial tree or an explicit package path.
        $compat = @('test', '--locked', '-p', 'larp-gpu', '--test', 'v072_cache_compat')
        if ($env:VODKA_SHADER_REPLACE_DIR -or (Test-Path -LiteralPath 'target\shader-replace')) {
            Invoke-Check $cargo $compat
        } else {
            Write-Host 'No target/shader-replace directory. Skipping build tree hashes.'
            Invoke-Check $cargo ($compat + @('--', '--skip', 'shipped_replacements'))
        }

        # Packages exclude retired shaders, so check the staged tree strictly.
        $staged = Join-Path $repo 'dist\exjin-win64\shader-replace'
        if (-not $env:VODKA_SHADER_REPLACE_DIR -and (Test-Path -LiteralPath $staged)) {
            try {
                $env:VODKA_SHADER_REPLACE_DIR = $staged
                Invoke-Check $cargo ($compat + @('--', '--exact', 'shipped_replacements'))
            } finally {
                $env:VODKA_SHADER_REPLACE_DIR = $null
            }
        }
    }

    if ($Scope -ne 'Runtime') {
        Set-Location -LiteralPath (Join-Path $repo 'launcher')
        $pnpm = Get-Command pnpm -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        $prefix = @()
        if (-not $pnpm) {
            $pnpm = Get-Command corepack -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
            if (-not $pnpm) { throw 'Launcher checks require pnpm or Corepack on PATH.' }
            $prefix = @('pnpm')
        }

        # Corepack shims can otherwise add packageManager to package.json.
        $autoPin = $env:COREPACK_ENABLE_AUTO_PIN
        try {
            $env:COREPACK_ENABLE_AUTO_PIN = '0'
            Invoke-Check $pnpm.Source ($prefix + @('install', '--frozen-lockfile'))
            Invoke-Check $pnpm.Source ($prefix + @('run', 'test'))
            # Tauri embeds this output. Reject a skipped build even on a warm checkout.
            $index = Join-Path $PWD 'dist\index.html'
            $previous = [IO.File]::GetLastWriteTimeUtc($index)
            Invoke-Check $pnpm.Source ($prefix + @('run', 'build'))
            $built = Get-Item -LiteralPath $index
            if ($built.PSIsContainer -or $built.Length -eq 0 -or $built.LastWriteTimeUtc -eq $previous) {
                throw "The frontend build did not regenerate $index."
            }
        } finally {
            $env:COREPACK_ENABLE_AUTO_PIN = $autoPin
        }

        Set-Location -LiteralPath (Join-Path $repo 'launcher\src-tauri')
        Invoke-Check $cargo @('test', '--locked')
    }
} finally {
    Pop-Location
}
Write-Host "$Scope checks passed."
