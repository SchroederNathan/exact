# Each row names the variable that receives one answer. Keep the last bit at the end
# so a short or long reply cannot silently change which features the host links.
read_plan_features() {
    plan_variables=
    for row in \
        has_accent_color:--has-accent-color \
        has_access_actions:--has-access-actions \
        has_access_sets:--has-access-sets \
        has_ibc:--has-app-sources \
        has_atoms:--has-atom-faces \
        has_atom_press:--has-atom-press \
        has_audio:--has-audio \
        has_backdrop_blur:--has-backdrop-blur \
        has_background_playback:--has-background-playback= \
        has_border_patterns:--has-border-patterns \
        has_shadows:--has-box-shadows \
        has_bundle_version:--has-bundle-version \
        has_button_value:--has-button-value \
        has_caret_color:--has-caret-color \
        has_catalogs:--has-catalogs \
        has_clipboard:--has-clipboard-writer= \
        has_clock:--has-clock \
        has_color_scheme:--has-color-scheme \
        has_colour_roles:--has-colour-roles \
        has_composition:--has-composition \
        has_context:--has-context-menus \
        has_date_picker:--has-date-picker \
        has_dialogs:--has-dialogs \
        has_disclosures:--has-disclosures \
        has_drag_timelines:--has-drag-timelines \
        has_exit_motion:--has-exit-motion \
        has_field_commands:--has-field-commands \
        has_field_decorations:--has-field-decorations \
        has_field_sizing:--has-field-sizing \
        has_focus_pairs:--has-focus-pairs \
        has_font_typography:--has-font-typography \
        has_fonts:--has-fonts \
        has_frame_tabs:--has-frame-tabs \
        has_frames:--has-frames \
        has_gradients:--has-gradients \
        has_haptics:--has-haptic-commands \
        has_head:--has-head \
        has_hit_slop:--has-hit-slop \
        has_hover_look:--has-hover-look \
        has_hrefs:--has-hrefs \
        has_image_blur:--has-image-blur \
        has_image_events:--has-image-events \
        has_image_sizes:--has-image-sizes \
        has_images:--has-images \
        has_inline_controls:--has-inline-controls \
        has_invokers:--has-invokers \
        has_key_routes:--has-key-routes \
        has_key_shortcuts:--has-key-shortcuts \
        has_keyboard_dismissal:--has-keyboard-dismissal \
        has_keyframes:--has-keyframes \
        has_layout_motion:--has-layout-motion \
        has_link_role:--has-link-role \
        has_placement:--has-list-placement \
        has_list_reveals:--has-list-reveals \
        has_live_options:--has-live-options \
        has_markdown:--has-markdown \
        has_media_artwork:--has-media-artwork \
        has_media_seek:--has-media-seek \
        has_motion_transaction:--has-motion-transaction \
        has_option_groups:--has-option-groups \
        has_option_lines:--has-option-lines \
        has_orientationlock:--has-orientationlock \
        has_own_spinbutton:--has-own-spinbutton \
        has_page:--has-page \
        has_pan:--has-pan \
        has_paragraphs:--has-paragraphs \
        has_player_events:--has-player-events \
        has_popover_anchor:--has-popover-anchor \
        has_popovers:--has-popovers \
        has_press_detail:--has-press-detail \
        has_press:--has-press-feedback \
        has_progress:--has-progress \
        has_pull_refresh:--has-pull-refresh \
        has_reduced_motion:--has-reduced-motion \
        has_resize:--has-resize \
        has_root_settings:--has-root-settings \
        has_rounded_clips:--has-rounded-clips \
        has_route_sheets:--has-route-sheets \
        has_route_zoom:--has-route-zoom \
        has_routes:--has-routes \
        has_scene_overflow:--has-scene-overflow \
        has_scroll_clip:--has-scroll-clip \
        has_scroll_drags:--has-scroll-drags \
        has_scroll_snap:--has-scroll-snap \
        has_select:--has-select \
        has_set_scheme:--has-set-scheme \
        has_share:--has-share \
        has_shared_elements:--has-shared-elements \
        has_shared_settings:--has-shared-settings \
        has_sizing_titles:--has-sizing-titles \
        has_slider:--has-slider \
        has_snap_changes:--has-snap-changes \
        sound_session:--has-sounds= \
        has_status_bar:--has-status-bar-style \
        has_swipe_toggles:--has-swipe-toggles \
        has_text_box:--has-text-box \
        has_text_decoration:--has-text-decoration \
        has_text_language:--has-text-language \
        has_text_selection:--has-text-selection \
        has_tile_reorder:--has-tile-reorder \
        has_time_picker:--has-time-picker \
        has_toggles:--has-toggles \
        has_transforms:--has-transforms \
        has_vectors:--has-vectors \
        has_vertical_input:--has-vertical-input \
        has_video:--has-video \
        has_video_alpha:--has-video-alpha \
        has_video_controls:--has-video-controls \
        has_video_policy:--has-video-policy \
        has_wakelock:--has-wakelock \
        has_wall_clock:--has-wall-clock \
        material_sp:--material-sp \
        has_tier2:--tier2-text
    do
        plan_variables="$plan_variables ${row%%:*}"
        query=${row#*:}
        case $query in
            *=) query="$query$app_dir/app.json" ;;
        esac
        set -- "$@" "$query"
    done
    plan_answers "$@" "$stage/assets/app.plan" > "$stage/plan-flags"
    # Only the variable names above split into words. The answers stay data.
    {
        read -r $plan_variables
        case $has_tier2 in
            0|1) ;;
            *) echo "Expected one answer per plan query and a final text shaping bit." >&2; exit 1 ;;
        esac
        if read -r extra || [ -n "$extra" ]; then
            echo "Expected one line of plan answers." >&2
            exit 1
        fi
    } < "$stage/plan-flags"
}

read_plan_features
# The paragraph's measurer takes the language of a plain text too.
if [ "$has_text_language" = 1 ]; then has_paragraphs=1; fi
