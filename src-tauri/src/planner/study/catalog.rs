use super::super::analytics::LEGACY_SESSION_SECONDS;
use super::{new_id, rows, sql, template, text, Clock, Subject};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub struct Direction {
    pub title: String,
    pub description: String,
    pub color: String,
    pub icon: String,
    pub starts_on: Option<String>,
    pub target_seconds: Option<i64>,
    pub topics: String,
    pub notes: String,
    pub status: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Book {
    pub title: String,
    pub author: Option<String>,
    pub genre: String,
    pub description: String,
    pub pages: Option<u32>,
    pub current_page: Option<u32>,
    pub starts_on: Option<String>,
    pub finished_on: Option<String>,
    pub rating: Option<u8>,
    pub notes: String,
    pub status: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Cover {
    mime: String,
    data: Vec<u8>,
}

#[derive(Serialize)]
struct DirectionRow {
    id: String,
    #[serde(flatten)]
    card: Direction,
    archived: bool,
    seconds: Option<i64>,
    sessions: u64,
}

#[derive(Serialize)]
struct BookRow {
    id: String,
    #[serde(flatten)]
    card: Book,
    archived: bool,
    has_cover: bool,
    seconds: Option<i64>,
    runs: u64,
    recorded_pages: bool,
}

#[derive(Serialize)]
pub struct Catalog {
    directions: Vec<DirectionRow>,
    books: Vec<BookRow>,
}

// P6 intervals are split into date totals. Earlier continuous sessions remain readable.
pub(super) fn actual_sql() -> String {
    format!(
        "CASE WHEN m.session_id IS NULL THEN {LEGACY_SESSION_SECONDS}
       ELSE (SELECT sum(d.seconds) FROM study_session_days d WHERE d.session_id=s.id) END"
    )
}

pub fn catalog(db: &Connection) -> Result<Catalog, String> {
    let actual = actual_sql();
    let directions = rows(db,&format!("SELECT l.id,l.title,l.description,l.color,l.icon,l.starts_on,l.target_seconds,l.topics,l.notes,
        l.status,l.archived,(SELECT sum({actual}) FROM time_sessions s LEFT JOIN study_sessions m ON m.session_id=s.id
        WHERE s.direction_id=l.id AND s.ended_at IS NOT NULL),
        (SELECT count(*) FROM time_sessions s WHERE s.direction_id=l.id AND s.ended_at IS NOT NULL)
        FROM learning_directions l ORDER BY l.archived,l.title COLLATE NOCASE,l.id"),[],|r|Ok(DirectionRow{
        id:r.get(0)?,card:Direction{title:r.get(1)?,description:r.get(2)?,color:r.get(3)?,icon:r.get(4)?,starts_on:r.get(5)?,
        target_seconds:r.get(6)?,topics:r.get(7)?,notes:r.get(8)?,status:r.get(9)?},archived:r.get(10)?,seconds:r.get(11)?,sessions:r.get(12)?,
    }))?;
    let books = rows(db,&format!("SELECT b.id,b.title,b.author,b.genre,b.description,b.pages,b.current_page,p.starts_on,p.finished_on,
        b.rating,b.notes,b.status,b.archived,EXISTS(SELECT 1 FROM study_book_covers c WHERE c.book_id=b.id),
        (SELECT sum(CASE WHEN e.session_id IS NULL THEN e.seconds ELSE {actual} END)
         FROM reading_entries e JOIN study_readings h ON h.id=e.run_id
         LEFT JOIN time_sessions s ON s.id=e.session_id LEFT JOIN study_sessions m ON m.session_id=s.id
         WHERE h.book_id=b.id AND (e.session_id IS NULL OR e.id=(SELECT min(x.id) FROM reading_entries x WHERE x.session_id=e.session_id))),
        (SELECT count(*) FROM study_readings h WHERE h.book_id=b.id),
        EXISTS(SELECT 1 FROM reading_entries e WHERE e.run_id=p.id AND e.page_to IS NOT NULL)
        FROM books b LEFT JOIN study_readings p ON p.book_id=b.id AND p.is_current=1
        ORDER BY b.archived,b.title COLLATE NOCASE,b.id"),[],|r|Ok(BookRow{
        id:r.get(0)?,card:Book{title:r.get(1)?,author:r.get(2)?,genre:r.get(3)?,description:r.get(4)?,pages:r.get(5)?,
        current_page:r.get(6)?,starts_on:r.get(7)?,finished_on:r.get(8)?,rating:r.get(9)?,notes:r.get(10)?,status:r.get(11)?},
        archived:r.get(12)?,has_cover:r.get(13)?,seconds:r.get(14)?,runs:r.get(15)?,recorded_pages:r.get(16)?,
    }))?;
    Ok(Catalog { directions, books })
}

pub fn cover(db: &Connection, id: &str) -> Result<Option<Cover>, String> {
    sql(db
        .query_row(
            "SELECT mime,data FROM study_book_covers WHERE book_id=?1",
            [id],
            |r| {
                Ok(Cover {
                    mime: r.get(0)?,
                    data: r.get(1)?,
                })
            },
        )
        .optional())
}

pub(super) fn save_direction(
    db: &Connection,
    id: Option<String>,
    draft: Direction,
) -> Result<String, String> {
    template::label(draft.title.trim())?;
    text(&draft.description, 4096)?;
    text(&draft.topics, 4096)?;
    text(&draft.notes, 4096)?;
    if draft
        .target_seconds
        .is_some_and(|seconds| !(1..=315_360_000).contains(&seconds))
    {
        return Err("Цель по времени должна быть положительной и не превышать десяти лет".into());
    }
    if !template::color(&draft.color)
        || !matches!(
            draft.icon.as_str(),
            "book" | "code" | "language" | "light" | "music" | "target"
        )
        || !matches!(draft.status.as_str(), "active" | "paused" | "finished")
    {
        return Err("Проверь цвет, значок и статус направления".into());
    }
    if let Some(date) = &draft.starts_on {
        template::date(date)?;
    }
    let is_new = id.is_none();
    let id = id.map_or_else(|| new_id(db, "learning"), Ok)?;
    if is_new {
        sql(db.execute(
            "INSERT INTO learning_directions(id,title) VALUES(?1,?2)",
            params![id, draft.title.trim()],
        ))?;
    }
    let changed = sql(db.execute(
        "UPDATE learning_directions SET title=?2,description=?3,color=?4,icon=?5,starts_on=?6,
        target_seconds=?7,topics=?8,notes=?9,status=?10 WHERE id=?1",
        params![
            id,
            draft.title.trim(),
            draft.description.trim(),
            draft.color,
            draft.icon,
            draft.starts_on,
            draft.target_seconds,
            draft.topics.trim(),
            draft.notes.trim(),
            draft.status
        ],
    ))?;
    if changed == 0 {
        return Err("Направление уже удалено".into());
    }
    Ok(id)
}

pub(super) fn save_book(
    db: &Connection,
    clock: &Clock,
    id: Option<String>,
    draft: Book,
    image: Option<Cover>,
    remove: bool,
) -> Result<String, String> {
    template::label(draft.title.trim())?;
    text(draft.author.as_deref().unwrap_or(""), 200)?;
    text(&draft.genre, 150)?;
    text(&draft.description, 4096)?;
    text(&draft.notes, 4096)?;
    let start = draft.starts_on.as_deref().map(template::date).transpose()?;
    let end = draft
        .finished_on
        .as_deref()
        .map(template::date)
        .transpose()?;
    if draft.pages == Some(0)
        || draft.pages.is_some_and(|p| p > 10_000_000)
        || draft
            .current_page
            .is_some_and(|p| p > draft.pages.unwrap_or(10_000_000))
        || draft.rating.is_some_and(|n| !(1..=5).contains(&n))
        || start.zip(end).is_some_and(|(a, b)| a > b)
        || end.is_some_and(|d| d > clock.day)
        || (end.is_some() && draft.status != "finished")
        || !matches!(
            draft.status.as_str(),
            "planned" | "reading" | "paused" | "finished"
        )
    {
        return Err("Проверь страницы, даты, оценку и статус книги".into());
    }
    let is_new = id.is_none();
    let id = id.map_or_else(|| new_id(db, "book"), Ok)?;
    if is_new {
        sql(db.execute(
            "INSERT INTO books(id,title) VALUES(?1,?2)",
            params![id, draft.title.trim()],
        ))?;
    }
    let run = current_run(db, &id)?;
    let recorded: Option<u32> = sql(db.query_row(
        "SELECT max(page_to) FROM reading_entries WHERE book_id=?1",
        [&id],
        |r| r.get(0),
    ))?;
    if recorded
        .zip(draft.pages)
        .is_some_and(|(used, total)| used > total)
    {
        return Err("В истории есть запись с большей страницей".into());
    }
    let old_page: Option<u32> = sql(db.query_row(
        "SELECT current_page FROM books WHERE id=?1",
        [&id],
        |r| r.get(0),
    ))?;
    if run.as_ref().is_some_and(|r| r.has_progress) && old_page != draft.current_page {
        return Err("Исправь страницу в истории чтения".into());
    }
    sql(db.execute("UPDATE books SET title=?2,author=?3,genre=?4,description=?5,pages=?6,current_page=?7,rating=?8,notes=?9,status=?10 WHERE id=?1",
        params![id,draft.title.trim(),draft.author.as_deref().map(str::trim).filter(|s|!s.is_empty()),draft.genre.trim(),
        draft.description.trim(),draft.pages,draft.current_page,draft.rating,draft.notes.trim(),draft.status]))?;
    let run_id = ensure_run(db, &id)?;
    sql(db.execute(
        "UPDATE study_readings SET starts_on=?2,finished_on=?3,
        baseline_page=CASE WHEN ?4 THEN baseline_page ELSE ?5 END WHERE id=?1",
        params![
            run_id,
            draft.starts_on,
            end.map(|d| d.to_string()),
            run.is_some_and(|r| r.has_progress),
            draft.current_page
        ],
    ))?;
    if remove {
        sql(db.execute("DELETE FROM study_book_covers WHERE book_id=?1", [&id]))?;
    }
    if let Some(image) = image {
        let valid = match image.mime.as_str() {
            "image/png" => image.data.starts_with(b"\x89PNG\r\n\x1a\n"),
            "image/jpeg" => image.data.starts_with(b"\xff\xd8\xff"),
            "image/webp" => {
                image.data.starts_with(b"RIFF") && image.data.get(8..12) == Some(b"WEBP")
            }
            _ => false,
        };
        if !valid || image.data.len() > 524288 {
            return Err("Выбери PNG, JPEG или WebP до 512 КиБ".into());
        }
        sql(db.execute(
            "INSERT INTO study_book_covers VALUES(?1,?2,?3)
            ON CONFLICT(book_id) DO UPDATE SET mime=excluded.mime,data=excluded.data",
            params![id, image.mime, image.data],
        ))?;
    }
    Ok(id)
}

pub(super) struct ReadingRun {
    pub id: String,
    has_progress: bool,
}

fn current_run(db: &Connection, id: &str) -> Result<Option<ReadingRun>, String> {
    sql(db.query_row("SELECT r.id,EXISTS(SELECT 1 FROM reading_entries e WHERE e.run_id=r.id AND e.page_to IS NOT NULL)
        FROM study_readings r WHERE r.book_id=?1 AND r.is_current=1",[id],|r|Ok(ReadingRun{id:r.get(0)?,has_progress:r.get(1)?})).optional())
}

pub(super) fn ensure_run(db: &Connection, id: &str) -> Result<String, String> {
    if let Some(run) = current_run(db, id)? {
        return Ok(run.id);
    }
    let run = new_id(db, "reading-run")?;
    sql(db.execute(
        "INSERT INTO study_readings(id,book_id,baseline_page)
        SELECT ?1,id,current_page FROM books WHERE id=?2",
        params![run, id],
    ))?;
    Ok(run)
}

pub(super) fn reread(db: &Connection, subject: &Subject, clock: &Clock) -> Result<(), String> {
    subject.title(db)?;
    let id = subject.id();
    let previous = ensure_run(db, id)?;
    let changed = sql(db.execute(
        "UPDATE study_readings SET is_current=0 WHERE id=?1
        AND (finished_on IS NOT NULL OR EXISTS(SELECT 1 FROM reading_entries e WHERE e.run_id=?1))",
        [previous],
    ))?;
    if changed == 0 {
        return Err("Сначала добавь запись текущего чтения или отметь книгу прочитанной".into());
    }
    sql(db.execute(
        "UPDATE books SET current_page=NULL,status='reading' WHERE id=?1",
        [id],
    ))?;
    let run = ensure_run(db, id)?;
    sql(db.execute(
        "UPDATE study_readings SET starts_on=?2 WHERE id=?1",
        params![run, clock.day.to_string()],
    ))?;
    Ok(())
}

pub(super) fn refresh_page(db: &Connection, book: &str, run: &str) -> Result<(), String> {
    sql(db.execute("UPDATE books SET current_page=(
        SELECT coalesce((SELECT e.page_to FROM reading_entries e LEFT JOIN time_sessions s ON s.id=e.session_id
          WHERE e.run_id=r.id AND e.page_to IS NOT NULL ORDER BY e.day DESC,s.started_at DESC,e.rowid DESC LIMIT 1),r.baseline_page)
        FROM study_readings r WHERE r.id=?2)
        WHERE id=?1 AND EXISTS(SELECT 1 FROM study_readings r WHERE r.id=?2 AND r.is_current=1)",params![book,run]))?;
    Ok(())
}

pub(super) fn archive(db: &Connection, subject: &Subject, archived: bool) -> Result<(), String> {
    let query = match subject {
        Subject::Learning { .. } => "UPDATE learning_directions SET archived=?2 WHERE id=?1",
        Subject::Reading { .. } => "UPDATE books SET archived=?2 WHERE id=?1",
    };
    if sql(db.execute(query, params![subject.id(), archived]))? == 0 {
        return Err("Карточка уже удалена".into());
    }
    Ok(())
}

pub(super) fn delete(db: &Connection, subject: &Subject) -> Result<(), String> {
    let query=match subject{
        Subject::Learning{..}=>"DELETE FROM learning_directions WHERE id=?1
            AND NOT EXISTS(SELECT 1 FROM time_sessions WHERE direction_id=?1)
            AND NOT EXISTS(SELECT 1 FROM study_task_links WHERE direction_id=?1)",
        Subject::Reading{..}=>"DELETE FROM books WHERE id=?1
            AND NOT EXISTS(SELECT 1 FROM reading_entries WHERE book_id=?1)
            AND NOT EXISTS(SELECT 1 FROM study_readings WHERE book_id=?1 AND finished_on IS NOT NULL)
            AND NOT EXISTS(SELECT 1 FROM study_task_links WHERE book_id=?1)",
    };
    if sql(db.execute(query, [subject.id()]))? == 0 {
        return Err(
            "Карточка связана с занятиями, чтением или расписанием. Перемести её в архив.".into(),
        );
    }
    Ok(())
}
