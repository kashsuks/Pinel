use crate::theme::ui_text;
use std::{path::Path, time::Duration};

use iced::{
    widget::{button, column, container, image, mouse_area, row, scrollable, tooltip, Space},
    Element, Length,
};

use crate::{
    features::{
        file_tree::{FileEntry, FileTree},
        git::{split_changes, ChangeKind, Commit, FileChange},
        git_graph::GraphRow,
        icons::{get_file_icon, get_folder_icon, icon_handle, IconAsset},
        virtual_list::{clamp_offset, spacer_heights, visible_range},
    },
    message::Message,
    theme::*,
    ui::{
        codicon::{self, Codicon},
        git_graph::{view_commit_row, ROW_HEIGHT},
        styles::{rename_input_style, sidebar_container_style, tree_button_style, tree_row_style},
    },
};

/// Height of one file tree row.
const TREE_ROW_HEIGHT: f32 = 26.0;
/// Gap between file tree rows, so neighbouring rounded highlights don't touch.
const TREE_ROW_GAP: f32 = 2.0;
/// Gap between a row's indent, icon and name.
const TREE_ROW_SPACING: f32 = 6.0;
/// Height of the project header above the file tree.
const TREE_HEADER_HEIGHT: f32 = 28.0;
/// Side of the square action buttons in the file tree header.
const TREE_ACTION_SIZE: f32 = 22.0;

/// Create an icon element from embedded bytes.
fn icon_widget<'a>(icon: IconAsset) -> Element<'a, Message> {
    image::Image::new(icon_handle(icon, ICON_SIZE as u32))
        .width(Length::Fixed(ICON_SIZE))
        .height(Length::Fixed(ICON_SIZE))
        .into()
}

/// The colour each status letter is drawn in.
pub(crate) fn change_color(kind: ChangeKind) -> iced::Color {
    let background = theme().bg_secondary;
    if background.r * 0.2126 + background.g * 0.7152 + background.b * 0.0722 > 0.5 {
        return match kind {
            ChangeKind::Modified | ChangeKind::TypeChanged => iced::Color::from_rgb8(135, 85, 5),
            ChangeKind::Added | ChangeKind::Untracked | ChangeKind::Copied => {
                iced::Color::from_rgb8(24, 112, 60)
            },
            ChangeKind::Deleted | ChangeKind::Conflicted => iced::Color::from_rgb8(164, 40, 49),
            ChangeKind::Renamed => iced::Color::from_rgb8(28, 83, 165),
            ChangeKind::Ignored => theme().text_muted,
        };
    }
    match kind {
        ChangeKind::Modified | ChangeKind::TypeChanged => iced::Color::from_rgb(0.98, 0.74, 0.18),
        ChangeKind::Added | ChangeKind::Untracked | ChangeKind::Copied => {
            iced::Color::from_rgb(0.36, 0.86, 0.42)
        },
        ChangeKind::Deleted | ChangeKind::Conflicted => iced::Color::from_rgb(0.92, 0.37, 0.37),
        ChangeKind::Renamed => iced::Color::from_rgb(0.40, 0.69, 0.98),
        ChangeKind::Ignored => theme().text_muted,
    }
}

/// Extra rows built above and below the viewport so fast scrolling never
/// shows a gap.
const OVERSCAN: usize = 6;

/// One line of the status section: a heading or a changed file.
enum StatusEntry<'a> {
    Header(String),
    Change(&'a FileChange, ChangeKind),
    /// Closing row that lists the remaining files when pressed.
    ShowMore(usize),
}

/// Changed files listed before the rest fold into a "show more" row.
///
/// Headings keep the true counts, so the cap never hides how much changed.
pub const MAX_CHANGES_SHOWN: usize = 2000;

/// How many rows from the end of the commit list the next page of history
/// starts loading.
pub const HISTORY_PREFETCH_ROWS: usize = 60;

/// Flattens staged and unstaged changes, with their headings, into one list
/// so it can be windowed by index.
///
/// At most `limit` files are listed in total; the rest are summed into a
/// closing [`StatusEntry::ShowMore`].
fn status_entries(changes: &[FileChange], limit: usize) -> Vec<StatusEntry<'_>> {
    let (staged, unstaged) = split_changes(changes);
    let total = staged.len() + unstaged.len();
    let mut entries = Vec::with_capacity(total.min(limit) + 3);
    let mut remaining = limit;

    if !staged.is_empty() {
        entries.push(StatusEntry::Header(format!(
            "Staged Changes ({})",
            staged.len()
        )));
        let take = staged.len().min(remaining);
        remaining -= take;
        entries.extend(
            staged
                .into_iter()
                .take(take)
                .filter_map(|c| c.staged_kind().map(|k| StatusEntry::Change(c, k))),
        );
    }
    if !unstaged.is_empty() {
        entries.push(StatusEntry::Header(format!("Changes ({})", unstaged.len())));
        let take = unstaged.len().min(remaining);
        remaining -= take;
        entries.extend(
            unstaged
                .into_iter()
                .take(take)
                .filter_map(|c| c.unstaged_kind().map(|k| StatusEntry::Change(c, k))),
        );
    }

    let hidden = total - (limit - remaining).min(total);
    if hidden > 0 {
        entries.push(StatusEntry::ShowMore(hidden));
    }
    entries
}

/// Which commits to build, given where the commit section sits in the list.
///
/// The section starts after every status entry plus the "Commits" heading,
/// so the scroll offset is measured from there.
fn commit_window(
    scroll_offset: f32,
    viewport_h: f32,
    status_len: usize,
    commit_len: usize,
) -> std::ops::Range<usize> {
    let section_top = (status_len + 1) as f32 * ROW_HEIGHT;
    visible_range(
        scroll_offset - section_top,
        viewport_h,
        ROW_HEIGHT,
        commit_len,
        OVERSCAN,
    )
}

/// The git panel: changed files, then the commit graph below them.
pub fn view_git_panel<'a>(
    changes: &'a [FileChange],
    history: &'a [Commit],
    graph: &'a [GraphRow],
    width: f32,
    scroll_offset: f32,
    viewport_h: f32,
    show_all_changes: bool,
) -> Element<'a, Message> {
    let mut items: Vec<Element<'a, Message>> = Vec::new();

    if changes.is_empty() && history.is_empty() {
        items.push(
            container(
                column![
                    ui_text("No changes").size(text_md()).color(theme().text_muted),
                    ui_text("Working tree is clean").size(text_xs()).color(theme().text_muted),
                ]
                .spacing(space_1())
                .align_x(iced::Alignment::Center),
            )
            .width(Length::Fill)
            .center_x(Length::Fill)
            .padding(space_4())
            .into(),
        );
    }

    let limit = if show_all_changes {
        usize::MAX
    } else {
        MAX_CHANGES_SHOWN
    };
    let entries = status_entries(changes, limit);
    let total_rows = entries.len()
        + if history.is_empty() {
            0
        } else {
            1 + history.len()
        };
    let scroll_offset = clamp_offset(scroll_offset, viewport_h, total_rows, ROW_HEIGHT);
    let range = visible_range(
        scroll_offset,
        viewport_h,
        ROW_HEIGHT,
        entries.len(),
        OVERSCAN,
    );
    let (above, below) = spacer_heights(&range, entries.len(), ROW_HEIGHT);

    if above > 0.0 {
        items.push(Space::new().height(Length::Fixed(above)).into());
    }
    for entry in &entries[range] {
        match entry {
            StatusEntry::Header(label) => items.push(section_header(label.clone())),
            StatusEntry::Change(change, kind) => items.extend(change_row(change, Some(*kind))),
            StatusEntry::ShowMore(hidden) => items.push(show_more_row(*hidden)),
        }
    }
    if below > 0.0 {
        items.push(Space::new().height(Length::Fixed(below)).into());
    }

    if !history.is_empty() {
        items.push(section_header("Commits".to_string()));
        let window = commit_window(scroll_offset, viewport_h, entries.len(), history.len());
        items.push(view_commit_graph(history, graph, width, window));
    }

    container(
        scrollable(column(items).spacing(0)).height(Length::Fill).on_scroll(|viewport| {
            Message::GitPanelScrolled {
                offset: viewport.absolute_offset().y,
                viewport: viewport.bounds().height,
                content: viewport.content_bounds().height,
            }
        }),
    )
    .width(Length::Fixed(width))
    .height(Length::Fill)
    .padding(iced::Padding {
        top: 14.0,
        right: 2.0,
        bottom: 2.0,
        left: space_1(),
    })
    .style(sidebar_container_style)
    .into()
}

/// One changed file: status letter, name, and its folder dimmed after it.
fn change_row<'a>(
    change: &'a FileChange,
    kind: Option<ChangeKind>,
) -> Option<Element<'a, Message>> {
    let kind = kind?;
    let mut line = row![
        ui_text(kind.letter())
            .size(text_xs())
            .color(change_color(kind))
            .width(Length::Fixed(16.0)),
        ui_text(change.display_name())
            .size(text_md())
            .wrapping(iced::widget::text::Wrapping::None),
    ]
    .spacing(space_1())
    .align_y(iced::Alignment::Center);

    let dir = change.parent_dir();
    if !dir.is_empty() {
        line = line.push(
            ui_text(dir)
                .size(text_xs())
                .color(theme().text_muted)
                .wrapping(iced::widget::text::Wrapping::None),
        );
    }

    Some(
        container(line)
            .padding(iced::Padding {
                top: 0.0,
                right: space_1(),
                bottom: 0.0,
                left: space_2(),
            })
            .width(Length::Fill)
            .height(Length::Fixed(ROW_HEIGHT))
            .align_y(iced::alignment::Vertical::Center)
            .clip(true)
            .into(),
    )
}

/// The row that expands the capped changed-file list.
fn show_more_row<'a>(hidden: usize) -> Element<'a, Message> {
    button(
        ui_text(format!("Show {hidden} more\u{2026}"))
            .size(text_sm())
            .color(theme().text_muted),
    )
    .on_press(Message::GitShowAllChanges)
    .style(tree_button_style)
    .padding(iced::Padding {
        top: 0.0,
        right: space_1(),
        bottom: 0.0,
        left: space_2(),
    })
    .width(Length::Fill)
    .height(Length::Fixed(ROW_HEIGHT))
    .into()
}

fn section_header<'a>(label: String) -> Element<'a, Message> {
    container(ui_text(label).size(text_xs()).color(theme().text_muted))
        .padding(iced::Padding {
            top: 0.0,
            right: space_1(),
            bottom: 0.0,
            left: space_1(),
        })
        .width(Length::Fill)
        .height(Length::Fixed(ROW_HEIGHT))
        .align_y(iced::alignment::Vertical::Center)
        .into()
}

/// One row per commit, with refs and a subject sized to the panel.
fn view_commit_graph<'a>(
    history: &'a [Commit],
    graph: &'a [GraphRow],
    width: f32,
    window: std::ops::Range<usize>,
) -> Element<'a, Message> {
    let (above, below) = spacer_heights(&window, history.len(), ROW_HEIGHT);

    let mut rows: Vec<Element<'a, Message>> = Vec::new();
    if above > 0.0 {
        rows.push(Space::new().height(Length::Fixed(above)).into());
    }
    rows.extend(
        history[window.clone()]
            .iter()
            .zip(&graph[window])
            .map(|(commit, graph_row)| view_commit_row(commit, graph_row, width)),
    );
    if below > 0.0 {
        rows.push(Space::new().height(Length::Fixed(below)).into());
    }

    column(rows).spacing(0).clip(true).into()
}

/// The explorer: a project header over the file tree, with the file in the
/// active tab (`active_path`) highlighted.
pub fn view_sidebar<'a>(
    file_tree: Option<&'a FileTree>,
    active_path: Option<&'a Path>,
    width: f32,
    rename_target: Option<&'a (std::path::PathBuf, bool)>,
    rename_input: &'a str,
    rename_input_id: iced::widget::Id,
) -> Element<'a, Message> {
    let body: Element<'a, Message> = match file_tree {
        Some(tree) => column![
            view_tree_header(tree),
            scrollable(view_file_tree(
                tree,
                active_path,
                rename_target,
                rename_input,
                rename_input_id,
            ))
            .height(Length::Fill),
        ]
        .spacing(space_1())
        .into(),
        None => scrollable(view_empty_sidebar()).height(Length::Fill).into(),
    };

    let sidebar = container(body)
        .width(Length::Fixed(width))
        .height(Length::Fill)
        .padding(iced::Padding {
            top: space_2(),
            right: space_1(),
            bottom: 2.0,
            left: space_1(),
        })
        .style(sidebar_container_style);

    // Wrap the whole panel (outside the scrollable) so right-clicks on
    // empty space - below the last row, in row gaps, anywhere the
    // scrollable's content doesn't cover - still open the context menu,
    // targeting the tree's root folder. Row-level mouse_areas are nested
    // inside and consume the event first when the click actually lands on
    // a row, so this only fires for genuine empty-space clicks.
    //
    // Note: this can't be done by making the scrollable's *content* fill
    // the panel - iced marks a vertical scrollable's content height as
    // "compressed", which makes Length::Fill resolve to the content's
    // intrinsic size instead of the available space, so it never actually
    // reaches the empty area below the rows.
    let sidebar: Element<'a, Message> = match file_tree {
        Some(tree) => mouse_area(sidebar)
            .on_right_press(Message::FileTreeContextMenuOpen(tree.root.clone(), true))
            .into(),
        None => sidebar.into(),
    };

    container(sidebar).padding(0).into()
}

/// The header above the file tree: the project folder's name, small,
/// uppercase and muted, with actions for the project root on the right.
fn view_tree_header<'a>(tree: &'a FileTree) -> Element<'a, Message> {
    let title = container(
        ui_text(project_label(&tree.root))
            .size(text_xs())
            .color(theme().text_muted)
            .font(iced::Font {
                weight: iced::font::Weight::Semibold,
                ..iced::Font::DEFAULT
            })
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .width(Length::Fill)
    .clip(true);

    container(
        row![
            title,
            tree_header_action(
                Codicon::NewFile,
                "New File",
                Message::FileTreeNewInRoot(false)
            ),
            tree_header_action(
                Codicon::NewFolder,
                "New Folder",
                Message::FileTreeNewInRoot(true)
            ),
            tree_header_action(Codicon::Refresh, "Refresh", Message::FileTreeRefresh),
            tree_header_action(
                Codicon::Ellipsis,
                "More Actions",
                Message::FileTreeContextMenuOpen(tree.root.clone(), true),
            ),
        ]
        .spacing(2)
        .align_y(iced::Alignment::Center),
    )
    .height(Length::Fixed(TREE_HEADER_HEIGHT))
    .align_y(iced::alignment::Vertical::Center)
    .padding(iced::Padding {
        top: 0.0,
        right: space_1(),
        bottom: 0.0,
        left: space_2(),
    })
    .into()
}

/// One icon button in the file tree header, labelled by a tooltip.
fn tree_header_action<'a>(icon: Codicon, label: &'a str, message: Message) -> Element<'a, Message> {
    let button = button(
        container(codicon::icon(icon, ICON_SIZE).color(theme().text_muted))
            .center(Length::Fixed(TREE_ACTION_SIZE)),
    )
    .on_press(message)
    .padding(0)
    .style(tree_row_style(false));

    tooltip(
        button,
        container(ui_text(label).size(text_sm()).color(theme().text_primary)),
        tooltip::Position::Bottom,
    )
    .delay(Duration::from_millis(600))
    .style(|_| container::Style {
        background: Some(theme().bg_secondary.into()),
        border: iced::Border {
            width: 1.0,
            color: theme().border_subtle,
            radius: radius_sm().into(),
        },
        ..Default::default()
    })
    .padding(space_1())
    .into()
}

/// The project's name for the header: its folder name, uppercased. Falls
/// back to the whole path for a root with no name, such as `/`.
fn project_label(root: &Path) -> String {
    root.file_name()
        .map_or_else(|| root.to_string_lossy(), |name| name.to_string_lossy())
        .to_uppercase()
}

fn view_file_tree<'a>(
    tree: &'a FileTree,
    active_path: Option<&'a Path>,
    rename_target: Option<&'a (std::path::PathBuf, bool)>,
    rename_input: &'a str,
    rename_input_id: iced::widget::Id,
) -> Element<'a, Message> {
    let context = TreeContext {
        tree,
        active_path,
        rename_target,
        rename_input,
        rename_input_id,
    };
    let mut items: Vec<Element<'a, Message>> = Vec::new();
    if tree.entries.is_empty() && tree.is_loading(&tree.root) {
        items.push(loading_row(0.0));
    }
    render_entries(&tree.entries, &context, 0, &mut items);
    column(items).spacing(TREE_ROW_GAP).into()
}

/// What every row of one file tree render shares.
struct TreeContext<'a> {
    tree: &'a FileTree,
    /// The file in the active tab, highlighted in the tree.
    active_path: Option<&'a Path>,
    rename_target: Option<&'a (std::path::PathBuf, bool)>,
    rename_input: &'a str,
    rename_input_id: iced::widget::Id,
}

/// One clickable file tree row: indent, icon and name, 26px tall.
fn tree_row<'a>(
    indent_width: f32,
    icon: IconAsset,
    name: &'a str,
    selected: bool,
    on_press: Message,
) -> iced::widget::Button<'a, Message> {
    // A button lays its content out from the top, so the row is centred
    // in a full-height container to sit in the middle of the highlight.
    button(
        container(
            row![
                Space::new().width(Length::Fixed(indent_width)),
                icon_widget(icon),
                ui_text(name).size(text_md()).wrapping(iced::widget::text::Wrapping::None),
            ]
            .spacing(TREE_ROW_SPACING)
            .align_y(iced::Alignment::Center),
        )
        .height(Length::Fill)
        .align_y(iced::alignment::Vertical::Center),
    )
    .style(tree_row_style(selected))
    .on_press(on_press)
    .padding(iced::Padding {
        top: 0.0,
        right: space_2(),
        bottom: 0.0,
        left: space_2(),
    })
    .height(Length::Fixed(TREE_ROW_HEIGHT))
    .width(Length::Fill)
    .clip(true)
}

/// A muted "Loading..." row shown while a folder's listing is on its way from remote server or
/// local
fn loading_row<'a>(indent_width: f32) -> Element<'a, Message> {
    container(
        row![
            Space::new().width(Length::Fixed(indent_width)),
            ui_text("Loading...").size(text_md()).color(theme().text_muted),
        ]
        .align_y(iced::Alignment::Center),
    )
    .padding([0.0, space_2()])
    .height(Length::Fixed(TREE_ROW_HEIGHT))
    .align_y(iced::alignment::Vertical::Center)
    .into()
}

fn view_empty_sidebar<'a>() -> Element<'a, Message> {
    let shortcut_hint = if cfg!(target_os = "macos") {
        "⌘ + Shift + O"
    } else {
        "Ctrl + Shift + O to open"
    };

    container(
        column![
            ui_text("No folder open").size(text_md()).color(theme().text_muted),
            ui_text(shortcut_hint).size(text_xs()).color(theme().text_muted),
        ]
        .spacing(space_1())
        .align_x(iced::Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_x(Length::Fill)
    .center_y(Length::Fill)
    .into()
}

fn render_entries<'a>(
    entries: &'a [FileEntry],
    context: &TreeContext<'a>,
    depth: usize,
    items: &mut Vec<Element<'a, Message>>,
) {
    let TreeContext {
        tree,
        active_path,
        rename_target,
        rename_input,
        ref rename_input_id,
    } = *context;

    let indent_width = INDENT_WIDTH * depth as f32;

    for entry in entries {
        match entry {
            FileEntry::Directory {
                path,
                name,
                children,
            } => {
                let is_expanded = tree.is_expanded(path);
                let is_renaming = rename_target.map(|(p, _)| p.as_path()) == Some(path.as_path());

                let row_el: Element<'a, Message> = if is_renaming {
                    render_rename_row(
                        indent_width,
                        get_folder_icon(name, is_expanded),
                        rename_input,
                        rename_input_id.clone(),
                    )
                } else {
                    let btn = tree_row(
                        indent_width,
                        get_folder_icon(name, is_expanded),
                        name,
                        false,
                        Message::FolderToggled(path.clone()),
                    );

                    mouse_area(btn)
                        .on_right_press(Message::FileTreeContextMenuOpen(path.clone(), true))
                        .into()
                };

                items.push(row_el);

                if is_expanded {
                    if children.is_empty() && tree.is_loading(path) {
                        items.push(loading_row(INDENT_WIDTH * (depth + 1) as f32));
                    }
                    render_entries(children, context, depth + 1, items);
                }
            },
            FileEntry::File { path, name } => {
                let is_renaming = rename_target.map(|(p, _)| p.as_path()) == Some(path.as_path());

                let row_el: Element<'a, Message> = if is_renaming {
                    render_rename_row(
                        indent_width,
                        get_file_icon(name),
                        rename_input,
                        rename_input_id.clone(),
                    )
                } else {
                    let btn = tree_row(
                        indent_width,
                        get_file_icon(name),
                        name,
                        active_path == Some(path.as_path()),
                        Message::FileClicked(path.clone()),
                    );

                    mouse_area(btn)
                        .on_right_press(Message::FileTreeContextMenuOpen(path.clone(), false))
                        .into()
                };

                items.push(row_el);
            },
        }
    }
}

fn render_rename_row<'a>(
    indent_width: f32,
    icon: IconAsset,
    rename_input: &'a str,
    rename_input_id: iced::widget::Id,
) -> Element<'a, Message> {
    let input = ui_text_input("", rename_input)
        .id(rename_input_id)
        .on_input(Message::FileTreeRenameInputChanged)
        .on_submit(Message::FileTreeRenameSubmit)
        .size(text_md())
        .padding(iced::Padding {
            top: 2.0,
            right: space_1(),
            bottom: 2.0,
            left: space_1(),
        })
        .style(rename_input_style)
        .width(Length::Fill);

    container(
        row![
            container(ui_text("")).width(Length::Fixed(indent_width)),
            icon_widget(icon),
            input,
        ]
        .spacing(TREE_ROW_SPACING)
        .align_y(iced::Alignment::Center),
    )
    .padding(iced::Padding {
        top: 0.0,
        right: space_2(),
        bottom: 0.0,
        left: space_2(),
    })
    .height(Length::Fixed(TREE_ROW_HEIGHT))
    .align_y(iced::alignment::Vertical::Center)
    .width(Length::Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn untracked(n: usize) -> Vec<FileChange> {
        (0..n)
            .map(|i| FileChange {
                path: format!("f{i}"),
                original_path: None,
                index: None,
                worktree: Some(ChangeKind::Untracked),
                conflicted: false,
            })
            .collect()
    }

    fn count_files(entries: &[StatusEntry<'_>]) -> usize {
        entries.iter().filter(|e| matches!(e, StatusEntry::Change(..))).count()
    }

    #[test]
    fn test_status_entries_under_the_cap_has_no_show_more() {
        let changes = untracked(5);
        let entries = status_entries(&changes, 10);
        assert_eq!(count_files(&entries), 5);
        assert!(!entries.iter().any(|e| matches!(e, StatusEntry::ShowMore(_))));
    }

    #[test]
    fn test_status_entries_over_the_cap_folds_the_rest() {
        let changes = untracked(5);
        let entries = status_entries(&changes, 3);
        assert_eq!(count_files(&entries), 3);
        assert!(matches!(entries.last(), Some(StatusEntry::ShowMore(2))));
    }

    #[test]
    fn test_status_entries_header_keeps_the_true_count() {
        let changes = untracked(5);
        let entries = status_entries(&changes, 1);
        assert!(matches!(entries.first(), Some(StatusEntry::Header(h)) if h == "Changes (5)"));
    }

    #[test]
    fn test_status_entries_unlimited_lists_everything() {
        let changes = untracked(50);
        let entries = status_entries(&changes, usize::MAX);
        assert_eq!(count_files(&entries), 50);
    }

    #[test]
    fn test_status_entries_cap_spans_staged_and_unstaged() {
        let mut changes = untracked(3);
        for i in 0..3 {
            changes.push(FileChange {
                path: format!("s{i}"),
                original_path: None,
                index: Some(ChangeKind::Added),
                worktree: None,
                conflicted: false,
            });
        }
        // staged are listed first, so a cap of 4 keeps 3 staged + 1 unstaged
        let entries = status_entries(&changes, 4);
        assert_eq!(count_files(&entries), 4);
        assert!(matches!(entries.last(), Some(StatusEntry::ShowMore(2))));
    }

    #[test]
    fn test_status_entries_empty() {
        assert!(status_entries(&[], 10).is_empty());
    }

    #[test]
    fn test_commit_window_top_of_panel_shows_no_commits() {
        // 10 status rows + the heading = 11 rows above the commits
        let window = commit_window(0.0, 10.0 * ROW_HEIGHT, 10, 500);
        assert_eq!(window, 0..OVERSCAN);
    }

    #[test]
    fn test_commit_window_starts_at_section_boundary() {
        // viewport top sits exactly on the first commit
        let window = commit_window(11.0 * ROW_HEIGHT, 10.0 * ROW_HEIGHT, 10, 500);
        assert_eq!(window, 0..(10 + OVERSCAN));
    }

    #[test]
    fn test_commit_window_scrolled_into_the_middle() {
        let window = commit_window(
            11.0 * ROW_HEIGHT + ROW_HEIGHT * 100.0,
            10.0 * ROW_HEIGHT,
            10,
            500,
        );
        assert_eq!(window, (100 - OVERSCAN)..(110 + OVERSCAN));
    }

    #[test]
    fn test_commit_window_clamped_at_the_end() {
        let window = commit_window(1_000_000.0, 10.0 * ROW_HEIGHT, 10, 500);
        assert_eq!(window, 500..500);
    }

    #[test]
    fn test_commit_window_no_status_entries() {
        let window = commit_window(ROW_HEIGHT, 10.0 * ROW_HEIGHT, 0, 500);
        assert_eq!(window, 0..(10 + OVERSCAN));
    }

    #[test]
    fn test_commit_window_empty_history() {
        assert_eq!(commit_window(0.0, 10.0 * ROW_HEIGHT, 10, 0), 0..0);
    }

    #[test]
    fn test_project_label_uppercases_folder_name() {
        assert_eq!(
            project_label(Path::new("/home/me/pinel-phantom")),
            "PINEL-PHANTOM"
        );
    }

    #[test]
    fn test_project_label_ignores_trailing_slash() {
        assert_eq!(project_label(Path::new("/home/me/Pinel/")), "PINEL");
    }

    #[test]
    fn test_project_label_root_without_name_uses_path() {
        assert_eq!(project_label(Path::new("/")), "/");
    }
}
