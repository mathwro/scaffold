use std::{
    io::{self, IsTerminal},
    path::Path,
};

use anyhow::{Result, ensure};
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::{
        event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
        execute,
    },
    layout::{
        Constraint::{Length, Min, Percentage},
        Layout, Rect,
    },
    style::{Style, Stylize},
    text::Line,
    widgets::{Block, List, ListItem, ListState, Paragraph, Wrap},
};
use ratatui_textarea::{CursorMove, TextArea};

use crate::{
    project,
    template::{Catalog, Environment, Template},
};
use KeyCode::{Char, Down, Enter, Esc, Up};

pub fn run(catalog: &mut Catalog) -> Result<()> {
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "Interactive mode needs a terminal; use 'scaffold --help' for CLI commands"
    );
    ratatui::run(|term| {
        let paste = execute!(io::stdout(), event::EnableBracketedPaste).is_ok();
        let result = browse(term, catalog);
        if paste {
            execute!(io::stdout(), event::DisableBracketedPaste)?;
        }
        result
    })
}

fn read() -> Result<Event> {
    loop {
        match event::read()? {
            Event::Key(key) if key.kind == KeyEventKind::Release => continue,
            // Windows reports AltGr characters such as {, } and \ as Ctrl+Alt.
            Event::Key(mut key)
                if matches!(key.code, Char(_))
                    && key
                        .modifiers
                        .contains(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                key.modifiers
                    .remove(KeyModifiers::CONTROL | KeyModifiers::ALT);
                return Ok(Event::Key(key));
            }
            Event::Key(key)
                if key.code == Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) =>
            {
                return Ok(Event::Key(KeyEvent::from(Esc)));
            }
            other => return Ok(other),
        }
    }
}

fn screen(
    term: &mut DefaultTerminal,
    title: &str,
    hints: &str,
    status: &str,
    render: impl FnOnce(&mut Frame, Rect),
) -> Result<()> {
    term.draw(|frame| {
        let [header, body, notice, footer] =
            Layout::vertical([Length(2), Min(1), Length(2), Length(2)]).areas(frame.area());
        let heading = Line::from(vec![
            " scaffold ".black().on_cyan().bold(),
            "  /  ".dark_gray(),
            title.bold(),
        ]);
        frame.render_widget(heading, header);
        render(frame, body);
        frame.render_widget(
            Paragraph::new(status).yellow().wrap(Wrap { trim: true }),
            notice,
        );
        frame.render_widget(
            Paragraph::new(hints).cyan().wrap(Wrap { trim: true }),
            footer,
        );
    })?;
    Ok(())
}

fn select<'a>(frame: &mut Frame, area: Rect, title: &'a str, items: List<'a>, index: usize) {
    let list = items
        .block(Block::bordered().title(title).cyan())
        .scroll_padding(1)
        .highlight_symbol("> ")
        .highlight_style(Style::new().black().on_cyan().bold());
    frame.render_stateful_widget(
        list,
        area,
        &mut ListState::default().with_selected(Some(index)),
    );
}

fn with_env<'a>(block: Block<'a>, template: &Template) -> Block<'a> {
    if template.is_python() {
        block.title_bottom(format!(" Python env: {} ", template.env.label()))
    } else {
        block
    }
}

struct ProjectOptions {
    env: Option<Environment>,
    docker: Option<bool>,
}

fn template_index(catalog: &Catalog, name: &str) -> usize {
    catalog
        .grouped()
        .iter()
        .position(|(_, n)| *n == name)
        .unwrap()
}

fn move_picker(
    term: &mut DefaultTerminal,
    catalog: &Catalog,
    name: &str,
    current: &str,
) -> Result<Option<String>> {
    let categories = catalog.category_names();
    let default = catalog.default_category(name);
    let mut index = categories.iter().position(|&c| c == current).unwrap();
    let title = format!("Move {name}");
    loop {
        screen(
            term,
            &title,
            "Up/Down select   Enter move   Esc cancel",
            "",
            |frame, area| {
                let items = categories.iter().map(|&category| {
                    let suffix = match (category == current, category == default) {
                        (true, true) => " (current, default)",
                        (true, false) => " (current)",
                        (false, true) => " (default)",
                        _ => "",
                    };
                    Line::from(vec![category.into(), suffix.dark_gray()])
                });
                select(
                    frame,
                    area,
                    " Destination category ",
                    List::new(items),
                    index,
                );
            },
        )?;
        let Event::Key(key) = read()? else { continue };
        match key.code {
            Esc => return Ok(None),
            Up => index = index.saturating_sub(1),
            Down => index = (index + 1).min(categories.len() - 1),
            Enter => return Ok(Some(categories[index].to_owned())),
            _ => {}
        }
    }
}

fn browse(term: &mut DefaultTerminal, catalog: &mut Catalog) -> Result<()> {
    let mut index = 0;
    let mut status = String::new();
    loop {
        let grouped = catalog.grouped();
        let (category, name) = grouped[index];
        let template = &catalog.templates[name];
        screen(
            term,
            "New project",
            "Up/Down browse  Tab category  Enter create  G new category  M move  Q quit\nN new  E edit  C copy  R rename  D delete  I import project  T import  X export",
            &status,
            |frame, area| {
                let [left, right] = Layout::horizontal([Percentage(36), Min(1)]).areas(area);
                let mut rows = Vec::new();
                let mut section = "";
                let mut active = 0;
                for (i, &(group, label)) in grouped.iter().enumerate() {
                    if section != group {
                        rows.push(ListItem::new(group).yellow().bold());
                        section = group;
                    }
                    if i == index {
                        active = rows.len();
                    }
                    rows.push(ListItem::new(label.as_str()));
                }
                select(frame, left, " Templates ", List::new(rows), active);
                let files = List::new(template.files.keys().map(String::as_str)).block(with_env(
                    Block::bordered().title(format!(" {name} / {} entries ", template.files.len())),
                    template,
                ));
                frame.render_widget(files, right);
            },
        )?;
        let Event::Key(key) = read()? else { continue };
        status.clear();
        match key.code {
            Esc | Char('q') => return Ok(()),
            Up => index = index.saturating_sub(1),
            Down => index = (index + 1).min(grouped.len() - 1),
            KeyCode::Tab => {
                index = (index + 1..grouped.len())
                    .find(|&i| grouped[i].0 != category)
                    .unwrap_or(0);
            }
            Enter => {
                let mut options = ProjectOptions {
                    env: template.is_python().then_some(template.env),
                    docker: template.dockerfile().map(|_| false),
                };
                if let Some(path) = prompt(
                    term,
                    &format!("Create from {name}"),
                    "New or empty project directory",
                    "",
                    Some(&mut options),
                    |_| Ok(()),
                )? {
                    screen(
                        term,
                        "Creating project",
                        "",
                        &format!("Creating {path}"),
                        |_, _| {},
                    )?;
                    status = match project::create(
                        Path::new(&path),
                        template,
                        options.env.unwrap_or_default(),
                        options.docker.unwrap_or_default(),
                        || {
                            confirm(
                                term,
                                &format!("Project created. Initialize a Git repository in {path}?"),
                            )
                        },
                    ) {
                        Ok(message) => message,
                        Err(e) => format!("{e:#}"),
                    };
                }
            }
            Char('g') => {
                if let Some(label) =
                    prompt(term, "New category", "Category name", "", None, |value| {
                        catalog.validate_new_category(value)
                    })?
                {
                    status = match catalog.create_category(label.clone()) {
                        Ok(()) => format!("Created {label}. Press M to move a template into it."),
                        Err(e) => format!("Cannot create category: {e:#}"),
                    };
                }
            }
            Char('m') => {
                if let Some(target) = move_picker(term, catalog, name, category)?
                    && target != category
                {
                    let name = name.clone();
                    match catalog.move_template(&name, &target) {
                        Ok(()) => {
                            index = template_index(catalog, &name);
                            status = format!("Moved {name} to {target}");
                        }
                        Err(e) => status = format!("Cannot move template: {e:#}"),
                    }
                }
            }
            Char('x') => {
                if !catalog.is_personal(name) {
                    status = "Only personal templates can be exported. Press C to copy.".into();
                    continue;
                }
                if let Some(path) = prompt(
                    term,
                    &format!("Export template / {name}"),
                    "Existing directory or new .toml path",
                    "",
                    None,
                    |_| Ok(()),
                )? {
                    status = match catalog.export(name, Path::new(&path)) {
                        Ok(saved) => format!("Exported to {}", saved.display()),
                        Err(e) => format!("Export failed: {e:#}"),
                    };
                }
            }
            Char('r') => {
                if !catalog.is_personal(name) {
                    status = "Built-in templates cannot be renamed. Press C to copy.".into();
                    continue;
                }
                let Some(new) = prompt(
                    term,
                    "Rename template",
                    "New template name",
                    name,
                    None,
                    |value| catalog.validate_new_name(value),
                )?
                else {
                    continue;
                };
                let old = name.clone();
                match catalog.rename(&old, &new) {
                    Ok(()) => {
                        index = template_index(catalog, &new);
                        status = format!("Renamed {old} to {new}");
                    }
                    Err(e) => status = format!("{e:#}"),
                }
            }
            Char('d') => {
                let Some(question) = catalog.deletion_prompt(name) else {
                    status = "Built-in templates cannot be deleted".into();
                    continue;
                };
                if confirm(term, &question)? {
                    let name = name.clone();
                    match catalog.delete(&name) {
                        Ok(()) => {
                            status = if catalog.templates.contains_key(&name) {
                                index = template_index(catalog, &name);
                                format!("Restored built-in template {name}")
                            } else {
                                index = index.min(catalog.templates.len() - 1);
                                format!("Deleted template {name}")
                            };
                        }
                        Err(e) => status = format!("{e:#}"),
                    }
                }
            }
            Char('n' | 'e' | 'c' | 'i' | 't') => {
                let title = match key.code {
                    Char('i') => "Import project",
                    Char('t') => "Import template",
                    _ => "New template",
                };
                let mut suggested = String::new();
                let draft = match key.code {
                    Char('i' | 't') => {
                        let from_file = key.code == Char('t');
                        let label = if from_file {
                            "Template file (.toml)"
                        } else {
                            "Existing project directory (. for current)"
                        };
                        let Some(path) = prompt(term, title, label, "", None, |value| {
                            let path = Path::new(value);
                            if from_file {
                                ensure!(
                                    path.is_file()
                                        && path
                                            .extension()
                                            .is_some_and(|ext| ext.eq_ignore_ascii_case("toml")),
                                    "Enter an existing .toml file"
                                );
                            } else {
                                ensure!(path.is_dir(), "Enter an existing directory");
                            }
                            Ok(())
                        })?
                        else {
                            continue;
                        };
                        screen(term, title, "", &format!("Reading {path}"), |_, _| {})?;
                        let path = Path::new(&path);
                        let result = if from_file {
                            suggested = path
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or_default()
                                .to_owned();
                            Template::from_file(path)
                        } else {
                            catalog.import(path)
                        };
                        match result {
                            Ok(draft) => draft,
                            Err(e) => {
                                status = format!("Import failed: {e:#}");
                                continue;
                            }
                        }
                    }
                    Char('n') => Template::default(),
                    _ => template.clone(),
                };
                let target = if key.code == Char('e') {
                    name.clone()
                } else {
                    let Some(new_name) =
                        prompt(term, title, "Template name", &suggested, None, |value| {
                            catalog.validate_new_name(value)
                        })?
                    else {
                        continue;
                    };
                    new_name
                };
                if edit_template(
                    term,
                    catalog,
                    &target,
                    draft,
                    matches!(key.code, Char('i' | 't')),
                )? {
                    index = template_index(catalog, &target);
                    status = format!("Saved {target} to your personal templates");
                }
            }
            _ => {}
        }
    }
}

fn prompt(
    term: &mut DefaultTerminal,
    title: &str,
    label: &str,
    initial: &str,
    mut options: Option<&mut ProjectOptions>,
    validate: impl Fn(&str) -> Result<()>,
) -> Result<Option<String>> {
    let mut input = TextArea::new(vec![initial.to_owned()]);
    input.move_cursor(CursorMove::End);
    input.set_cursor_line_style(Style::default());
    input.set_block(Block::bordered().title(format!(" {label} ")).cyan());
    let mut error = String::new();
    let hints = if options.is_some() {
        "Enter create project   Esc cancel"
    } else {
        "Enter accept   Esc cancel"
    };
    loop {
        screen(term, title, hints, &error, |frame, area| {
            let [field, info] = Layout::vertical([Length(3), Min(1)]).areas(area);
            frame.render_widget(&input, field);
            if let Some(settings) = &options {
                let mut lines = Vec::new();
                if let Some(env) = settings.env {
                    lines.push(Line::from(vec![
                        " Tab  Python .venv: ".into(),
                        env.label().cyan().bold(),
                    ]));
                }
                if let Some(enabled) = settings.docker {
                    let state = if enabled { "on" } else { "off" };
                    lines.push(Line::from(vec![
                        " F2   Dockerfile + .dockerignore: ".into(),
                        state.cyan().bold(),
                    ]));
                }
                frame.render_widget(Paragraph::new(lines), info);
            }
        })?;
        match read()? {
            Event::Key(key) => match key.code {
                Esc => return Ok(None),
                Enter => {
                    let value = input.lines()[0].trim();
                    if value.is_empty() {
                        error = format!("Enter a value for {label}");
                    } else if let Err(e) = validate(value) {
                        error = e.to_string();
                    } else {
                        return Ok(Some(value.to_owned()));
                    }
                }
                KeyCode::Tab => {
                    if let Some(env) = options.as_mut().and_then(|o| o.env.as_mut()) {
                        *env = env.next();
                    }
                }
                KeyCode::F(2) => {
                    if let Some(docker) = options.as_mut().and_then(|o| o.docker.as_mut()) {
                        *docker = !*docker;
                    }
                }
                _ if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    input.input(key);
                }
                _ => {}
            },
            Event::Paste(text) => {
                input.insert_str(text.lines().next().unwrap_or_default());
            }
            _ => {}
        }
    }
}

fn edit_template(
    term: &mut DefaultTerminal,
    catalog: &mut Catalog,
    name: &str,
    mut draft: Template,
    importing: bool,
) -> Result<bool> {
    let title = format!("Edit template / {name}");
    let mut index = 0;
    let mut status = if importing {
        format!(
            "Imported {} entries. Check for secrets and replace project-specific names before saving.",
            draft.files.len()
        )
    } else {
        String::new()
    };
    loop {
        let selected = draft.files.iter().nth(index);
        screen(
            term,
            &title,
            if draft.is_python() {
                "Up/Down select   Enter edit   A file   F folder   R rename   D remove\nV env   F2 optional Dockerfile   S save template   Esc cancel"
            } else {
                "Up/Down select   Enter edit   A file   F folder   R rename   D remove\nF2 optional Dockerfile   S save template   Esc cancel"
            },
            &status,
            |frame, area| {
                let [left, right] = Layout::horizontal([Percentage(36), Min(1)]).areas(area);
                select(
                    frame,
                    left,
                    " Paths ",
                    List::new(draft.files.keys().map(String::as_str)),
                    index,
                );
                let preview = match selected {
                    None => "A adds a file. F adds a folder.\nUse / for nested paths.",
                    Some((path, _)) if path.ends_with('/') => {
                        "Creates this folder even when empty.\nRename or remove affects only this entry."
                    }
                    Some((_, text)) => text.as_str(),
                };
                frame.render_widget(
                    Paragraph::new(preview)
                        .block(with_env(Block::bordered().title(" Preview "), &draft)),
                    right,
                );
            },
        )?;
        let Event::Key(key) = read()? else { continue };
        status.clear();
        match key.code {
            Esc => {
                if confirm(term, "Discard this template draft?")? {
                    return Ok(false);
                }
            }
            Up => index = index.saturating_sub(1),
            Down => index = (index + 1).min(draft.files.len().saturating_sub(1)),
            Char('v') if draft.is_python() => draft.env = draft.env.next(),
            KeyCode::F(2) => {
                if let Some(body) = edit_body(
                    term,
                    "Optional Dockerfile (clear to remove)",
                    draft.dockerfile.as_deref().unwrap_or_default(),
                )? {
                    draft.dockerfile = (!body.trim().is_empty()).then_some(body);
                    if draft.dockerfile.is_some() && draft.dockerfile().is_none() {
                        status = "An existing Dockerfile or .dockerignore disables the optional Dockerfile".into();
                    }
                }
            }
            Char('s') => match catalog.save(name, &draft) {
                Ok(()) => return Ok(true),
                Err(e) => status = format!("Save failed: {e:#}"),
            },
            Char('a' | 'f' | 'r') => {
                let old = if key.code == Char('r') {
                    let Some((path, _)) = selected else { continue };
                    Some(path.clone())
                } else {
                    None
                };
                let folder =
                    key.code == Char('f') || old.as_ref().is_some_and(|p| p.ends_with('/'));
                let Some(mut path) = prompt(
                    term,
                    &title,
                    if folder {
                        "Relative folder path"
                    } else {
                        "Relative file path"
                    },
                    old.as_deref().unwrap_or_default().trim_end_matches('/'),
                    None,
                    |path| {
                        if folder && !path.ends_with('/') {
                            return draft.validate_path(&format!("{path}/"), old.as_deref());
                        }
                        ensure!(folder || !path.ends_with('/'), "Press F to add a folder");
                        draft.validate_path(path, old.as_deref())
                    },
                )?
                else {
                    continue;
                };
                if folder && !path.ends_with('/') {
                    path.push('/');
                }
                let body = if let Some(old) = old {
                    draft.files.remove(&old).unwrap()
                } else if folder {
                    String::new()
                } else if let Some(body) = edit_body(term, &path, "")? {
                    body
                } else {
                    continue;
                };
                draft.files.insert(path.clone(), body);
                index = draft.files.keys().position(|p| p == &path).unwrap();
            }
            Enter => {
                if let Some((path, text)) = selected
                    && !path.ends_with('/')
                    && let Some(body) = edit_body(term, path, text)?
                {
                    draft.files.insert(path.clone(), body);
                }
            }
            Char('d') => {
                if let Some((path, _)) = selected
                    && confirm(term, &format!("Remove {path} from draft?"))?
                {
                    draft.files.remove(&path.clone());
                    index = index.min(draft.files.len().saturating_sub(1));
                }
            }
            _ => {}
        }
    }
}

fn confirm(term: &mut DefaultTerminal, question: &str) -> Result<bool> {
    loop {
        screen(
            term,
            "Confirm",
            "Y yes   N or Enter no",
            "",
            |frame, area| {
                frame.render_widget(
                    Paragraph::new(question).yellow().wrap(Wrap { trim: true }),
                    area,
                )
            },
        )?;
        if let Event::Key(key) = read()? {
            match key.code {
                Char('y' | 'Y') => return Ok(true),
                Char('n' | 'N') | Enter | Esc => return Ok(false),
                _ => {}
            }
        }
    }
}

fn edit_body(term: &mut DefaultTerminal, path: &str, text: &str) -> Result<Option<String>> {
    let mut editor = TextArea::new(text.split('\n').map(str::to_owned).collect());
    editor.set_line_number_style(Style::new().dark_gray());
    editor.set_cursor_line_style(Style::default());
    editor.set_block(Block::bordered().title(format!(" {path} ")));
    loop {
        screen(
            term,
            "Edit file",
            "Ctrl+S or F2 apply to draft   Esc cancel",
            "{{name}} directory name   {{slug}} lowercase package name",
            |frame, area| frame.render_widget(&editor, area),
        )?;
        match read()? {
            Event::Key(key) if key.code == Esc => return Ok(None),
            Event::Key(key)
                if key.code == KeyCode::F(2)
                    || (key.code == Char('s') && key.modifiers.contains(KeyModifiers::CONTROL)) =>
            {
                return Ok(Some(editor.lines().join("\n")));
            }
            Event::Key(key) => {
                editor.input(key);
            }
            Event::Paste(text) => {
                editor.insert_str(text);
            }
            _ => {}
        }
    }
}
