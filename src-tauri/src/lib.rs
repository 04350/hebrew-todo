use chrono::{Local, NaiveDateTime};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, process::Command, sync::Mutex};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_notification::NotificationExt;

struct Db(Mutex<Connection>, PathBuf);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Task {
    id: i64,
    title: String,
    description: String,
    due_date: Option<String>,
    due_time: Option<String>,
    priority: String,
    category_id: Option<i64>,
    completed_at: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Category {
    id: i64,
    name: String,
    color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reminder {
    id: i64,
    task_id: i64,
    remind_at: String,
    fired_at: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TaskInput {
    id: Option<i64>,
    title: String,
    description: String,
    due_date: Option<String>,
    due_time: Option<String>,
    priority: String,
    category_id: Option<i64>,
    reminders: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CategoryInput {
    id: Option<i64>,
    name: String,
    color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BackupReminder {
    remind_at: String,
    fired_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BackupTask {
    id: i64,
    title: String,
    description: String,
    due_date: Option<String>,
    due_time: Option<String>,
    priority: String,
    category_id: Option<i64>,
    completed_at: Option<String>,
    created_at: String,
    updated_at: String,
    reminders: Vec<BackupReminder>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Backup {
    schema_version: u32,
    exported_at: String,
    tasks: Vec<BackupTask>,
    categories: Vec<Category>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SaveResult {
    task: Task,
    reminder_warnings: Vec<String>,
}

fn now() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

fn parse_reminder(value: &str) -> Result<NaiveDateTime, String> {
    NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M")
        .or_else(|_| NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S"))
        .map_err(|_| format!("מועד התזכורת אינו תקין: {value}"))
}

fn open_db(app: &tauri::App) -> Result<(Connection, PathBuf), Box<dyn std::error::Error>> {
    let dir = app.path().app_data_dir()?;
    fs::create_dir_all(&dir)?;
    let connection = Connection::open(dir.join("hebrew-todo.sqlite3"))?;
    connection.pragma_update(None, "foreign_keys", "ON")?;
    connection.pragma_update(None, "journal_mode", "WAL")?;
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS categories(
           id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE, color TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS tasks(
           id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
           due_date TEXT, due_time TEXT, priority TEXT NOT NULL DEFAULT 'normal',
           category_id INTEGER REFERENCES categories(id) ON DELETE SET NULL,
           completed_at TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS reminders(
           id INTEGER PRIMARY KEY AUTOINCREMENT, task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
           remind_at TEXT NOT NULL, fired_at TEXT);
         CREATE INDEX IF NOT EXISTS reminders_pending ON reminders(remind_at,fired_at);"
    )?;
    Ok((connection, dir))
}

fn row_task(row: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: row.get(0)?, title: row.get(1)?, description: row.get(2)?,
        due_date: row.get(3)?, due_time: row.get(4)?, priority: row.get(5)?,
        category_id: row.get(6)?, completed_at: row.get(7)?, created_at: row.get(8)?, updated_at: row.get(9)?,
    })
}
fn row_category(row: &rusqlite::Row<'_>) -> rusqlite::Result<Category> {
    Ok(Category { id: row.get(0)?, name: row.get(1)?, color: row.get(2)? })
}
fn row_reminder(row: &rusqlite::Row<'_>) -> rusqlite::Result<Reminder> {
    Ok(Reminder { id: row.get(0)?, task_id: row.get(1)?, remind_at: row.get(2)?, fired_at: row.get(3)? })
}
fn get_task(c: &Connection, id: i64) -> Result<Task, String> {
    c.query_row("SELECT id,title,description,due_date,due_time,priority,category_id,completed_at,created_at,updated_at FROM tasks WHERE id=?1", [id], row_task)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_tasks(db: State<'_, Db>) -> Result<Vec<Task>, String> {
    let c = db.0.lock().map_err(|_| "מסד הנתונים נעול".to_string())?;
    let mut s = c.prepare("SELECT id,title,description,due_date,due_time,priority,category_id,completed_at,created_at,updated_at FROM tasks ORDER BY CASE WHEN completed_at IS NULL THEN 0 ELSE 1 END,COALESCE(due_date,'9999-12-31'),COALESCE(due_time,'23:59'),id DESC").map_err(|e| e.to_string())?;
    let rows = s.query_map([], row_task).map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

#[tauri::command]
fn list_categories(db: State<'_, Db>) -> Result<Vec<Category>, String> {
    let c = db.0.lock().map_err(|_| "מסד הנתונים נעול".to_string())?;
    let mut s = c.prepare("SELECT id,name,color FROM categories ORDER BY name COLLATE NOCASE").map_err(|e| e.to_string())?;
    let rows = s.query_map([], row_category).map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

#[tauri::command]
fn list_reminders(db: State<'_, Db>) -> Result<Vec<Reminder>, String> {
    let c = db.0.lock().map_err(|_| "מסד הנתונים נעול".to_string())?;
    let mut s = c.prepare("SELECT r.id,r.task_id,r.remind_at,r.fired_at FROM reminders r JOIN tasks t ON t.id=r.task_id ORDER BY r.remind_at").map_err(|e| e.to_string())?;
    let rows = s.query_map([], row_reminder).map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_task(db: State<'_, Db>, input: TaskInput) -> Result<SaveResult, String> {
    let title = input.title.trim();
    if title.is_empty() { return Err("יש להזין שם למשימה.".into()); }
    if title.chars().count() > 180 { return Err("שם המשימה ארוך מדי.".into()); }
    if !["high","normal","low"].contains(&input.priority.as_str()) { return Err("העדיפות אינה תקינה.".into()); }
    let mut reminders = input.reminders;
    reminders.sort(); reminders.dedup();
    for reminder in &reminders {
        if parse_reminder(reminder)? <= Local::now().naive_local() {
            return Err("יש לבחור מועד תזכורת עתידי.".into());
        }
    }
    let mut c = db.0.lock().map_err(|_| "מסד הנתונים נעול".to_string())?;
    let old_ids = if let Some(id) = input.id {
        let mut s = c.prepare("SELECT id FROM reminders WHERE task_id=?1").map_err(|e| e.to_string())?;
        let rows = s.query_map([id], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
    } else { Vec::new() };
    let stamp = now();
    let due_date = input.due_date.filter(|v| !v.trim().is_empty());
    let due_time = input.due_time.filter(|v| !v.trim().is_empty());
    let tx = c.transaction().map_err(|e| e.to_string())?;
    let task_id = if let Some(id) = input.id {
        let changed = tx.execute("UPDATE tasks SET title=?1,description=?2,due_date=?3,due_time=?4,priority=?5,category_id=?6,updated_at=?7 WHERE id=?8",
            params![title,input.description,due_date,due_time,input.priority,input.category_id,stamp,id]).map_err(|e| e.to_string())?;
        if changed == 0 { return Err("המשימה לא נמצאה.".into()); }
        tx.execute("DELETE FROM reminders WHERE task_id=?1",[id]).map_err(|e| e.to_string())?;
        id
    } else {
        tx.execute("INSERT INTO tasks(title,description,due_date,due_time,priority,category_id,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?7)",
            params![title,input.description,due_date,due_time,input.priority,input.category_id,stamp]).map_err(|e| e.to_string())?;
        tx.last_insert_rowid()
    };
    for reminder in &reminders {
        tx.execute("INSERT INTO reminders(task_id,remind_at) VALUES(?1,?2)",params![task_id,reminder]).map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    drop(c);
    for id in old_ids { cancel_schedule(id); }
    let pending = {
        let c = db.0.lock().map_err(|_| "מסד הנתונים נעול".to_string())?;
        let mut s = c.prepare("SELECT r.id,r.remind_at FROM reminders r JOIN tasks t ON t.id=r.task_id WHERE r.task_id=?1 AND r.fired_at IS NULL AND t.completed_at IS NULL").map_err(|e| e.to_string())?;
        let rows = s.query_map([task_id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?))).map_err(|e|e.to_string())?;
        rows.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?
    };
    let mut warnings=Vec::new();
    for (id,at) in pending { if let Err(e)=schedule(id,&at){warnings.push(e);} }
    let c=db.0.lock().map_err(|_|"מסד הנתונים נעול".to_string())?;
    Ok(SaveResult{task:get_task(&c,task_id)?,reminder_warnings:warnings})
}

#[tauri::command]
fn delete_task(db: State<'_, Db>, task_id: i64) -> Result<(), String> {
    let c=db.0.lock().map_err(|_|"מסד הנתונים נעול".to_string())?;
    let mut s=c.prepare("SELECT id FROM reminders WHERE task_id=?1").map_err(|e|e.to_string())?;
    let rows=s.query_map([task_id],|r|r.get::<_,i64>(0)).map_err(|e|e.to_string())?;
    let ids=rows.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
    drop(s);
    c.execute("DELETE FROM tasks WHERE id=?1",[task_id]).map_err(|e|e.to_string())?;
    drop(c);
    for id in ids { cancel_schedule(id); }
    Ok(())
}

#[tauri::command]
fn set_task_completed(db: State<'_, Db>, task_id: i64, completed: bool) -> Result<(), String> {
    let c=db.0.lock().map_err(|_|"מסד הנתונים נעול".to_string())?;
    let stamp=if completed {Some(now())} else {None};
    let changed=c.execute("UPDATE tasks SET completed_at=?1,updated_at=?2 WHERE id=?3",params![stamp,now(),task_id]).map_err(|e|e.to_string())?;
    if changed==0{return Err("המשימה לא נמצאה.".into());}
    let mut s=c.prepare("SELECT id,remind_at FROM reminders WHERE task_id=?1 AND fired_at IS NULL").map_err(|e|e.to_string())?;
    let rows=s.query_map([task_id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?))).map_err(|e|e.to_string())?;
    let pending=rows.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
    drop(s);drop(c);
    for (id,at) in pending { if completed {cancel_schedule(id)} else {let _=schedule(id,&at);} }
    Ok(())
}

#[tauri::command]
fn save_category(db: State<'_, Db>, input: CategoryInput) -> Result<Category, String> {
    let name=input.name.trim();
    if name.is_empty(){return Err("יש להזין שם לקטגוריה.".into());}
    if name.chars().count()>40{return Err("שם הקטגוריה ארוך מדי.".into());}
    if input.color.len()!=7||!input.color.starts_with('#'){return Err("צבע הקטגוריה אינו תקין.".into());}
    let c=db.0.lock().map_err(|_|"מסד הנתונים נעול".to_string())?;
    let id=if let Some(id)=input.id{
        c.execute("UPDATE categories SET name=?1,color=?2 WHERE id=?3",params![name,input.color,id]).map_err(|e|format!("לא ניתן לשמור קטגוריה: {e}"))?;id
    }else{
        c.execute("INSERT INTO categories(name,color) VALUES(?1,?2)",params![name,input.color]).map_err(|e|format!("לא ניתן ליצור קטגוריה: {e}"))?;c.last_insert_rowid()
    };
    c.query_row("SELECT id,name,color FROM categories WHERE id=?1",[id],row_category).map_err(|e|e.to_string())
}

#[tauri::command]
fn delete_category(db: State<'_, Db>, category_id: i64) -> Result<(), String> {
    let c=db.0.lock().map_err(|_|"מסד הנתונים נעול".to_string())?;
    c.execute("UPDATE tasks SET category_id=NULL WHERE category_id=?1",[category_id]).map_err(|e|e.to_string())?;
    c.execute("DELETE FROM categories WHERE id=?1",[category_id]).map_err(|e|e.to_string())?;
    Ok(())
}

#[tauri::command]
fn export_backup(db: State<'_, Db>) -> Result<Backup, String> {
    let c=db.0.lock().map_err(|_|"מסד הנתונים נעול".to_string())?;
    let categories={
        let mut s=c.prepare("SELECT id,name,color FROM categories ORDER BY id").map_err(|e|e.to_string())?;
        let rows=s.query_map([],row_category).map_err(|e|e.to_string())?;
        rows.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?
    };
    let tasks={
        let mut s=c.prepare("SELECT id,title,description,due_date,due_time,priority,category_id,completed_at,created_at,updated_at FROM tasks ORDER BY id").map_err(|e|e.to_string())?;
        let rows=s.query_map([],row_task).map_err(|e|e.to_string())?;
        let all=rows.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
        let mut out=Vec::new();
        for t in all{
            let mut rs=c.prepare("SELECT remind_at,fired_at FROM reminders WHERE task_id=?1 ORDER BY id").map_err(|e|e.to_string())?;
            let rows=rs.query_map([t.id],|r|Ok(BackupReminder{remind_at:r.get(0)?,fired_at:r.get(1)?})).map_err(|e|e.to_string())?;
            let rr=rows.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
            out.push(BackupTask{id:t.id,title:t.title,description:t.description,due_date:t.due_date,due_time:t.due_time,priority:t.priority,category_id:t.category_id,completed_at:t.completed_at,created_at:t.created_at,updated_at:t.updated_at,reminders:rr});
        }
        out
    };
    Ok(Backup{schema_version:1,exported_at:now(),tasks,categories})
}

#[tauri::command]
fn restore_backup(db: State<'_, Db>, backup: Backup) -> Result<(), String> {
    if backup.schema_version!=1{return Err("גרסת הגיבוי אינה נתמכת.".into());}
    if backup.tasks.len()>100000||backup.categories.len()>2000{return Err("קובץ הגיבוי גדול מדי.".into());}
    for t in &backup.tasks{
        if t.title.trim().is_empty()||t.title.chars().count()>180||!["high","normal","low"].contains(&t.priority.as_str()){
            return Err("קובץ הגיבוי מכיל נתוני משימה לא תקינים.".into());
        }
    }
    let mut c=db.0.lock().map_err(|_|"מסד הנתונים נעול".to_string())?;
    let tx=c.transaction().map_err(|e|e.to_string())?;
    tx.execute("DELETE FROM reminders",[]).map_err(|e|e.to_string())?;
    tx.execute("DELETE FROM tasks",[]).map_err(|e|e.to_string())?;
    tx.execute("DELETE FROM categories",[]).map_err(|e|e.to_string())?;
    for cat in &backup.categories{tx.execute("INSERT INTO categories(id,name,color) VALUES(?1,?2,?3)",params![cat.id,cat.name,cat.color]).map_err(|e|e.to_string())?;}
    for t in &backup.tasks{
        tx.execute("INSERT INTO tasks(id,title,description,due_date,due_time,priority,category_id,completed_at,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",params![t.id,t.title,t.description,t.due_date,t.due_time,t.priority,t.category_id,t.completed_at,t.created_at,t.updated_at]).map_err(|e|e.to_string())?;
        for r in &t.reminders{tx.execute("INSERT INTO reminders(task_id,remind_at,fired_at) VALUES(?1,?2,?3)",params![t.id,r.remind_at,r.fired_at]).map_err(|e|e.to_string())?;}
    }
    tx.commit().map_err(|e|e.to_string())?;
    drop(c);
    let _=reschedule_all(&db.0);
    Ok(())
}

#[tauri::command]
fn reschedule_reminders(db: State<'_, Db>) -> Result<Vec<String>, String> {
    reschedule_all(&db.0)
}

fn reschedule_all(database:&Mutex<Connection>)->Result<Vec<String>,String>{
    let c=database.lock().map_err(|_|"מסד הנתונים נעול".to_string())?;
    let mut s=c.prepare("SELECT r.id,r.remind_at FROM reminders r JOIN tasks t ON t.id=r.task_id WHERE r.fired_at IS NULL AND t.completed_at IS NULL ORDER BY r.remind_at").map_err(|e|e.to_string())?;
    let rows=s.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?))).map_err(|e|e.to_string())?;
    let items=rows.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
    drop(s);drop(c);
    let now=Local::now().naive_local();
    let mut warnings=Vec::new();
    for (id,at) in items{
        match parse_reminder(&at){
            Ok(dt) if dt>now=>if let Err(e)=schedule(id,&at){warnings.push(e)},
            Ok(_)=>cancel_schedule(id),
            Err(e)=>warnings.push(e),
        }
    }
    Ok(warnings)
}

fn schedule(id:i64,at:&str)->Result<(),String>{
    #[cfg(target_os="windows")]
    { schedule_windows(id,at) }
    #[cfg(not(target_os="windows"))]
    {let _=(id,at);Ok(())}
}
fn cancel_schedule(id:i64){
    #[cfg(target_os="windows")]
    {let name=format!("HebrewTodo_Reminder_{id}");let _=Command::new("schtasks").args(["/Delete","/TN",&name,"/F"]).output();}
    #[cfg(not(target_os="windows"))]
    {let _=id;}
}
#[cfg(target_os="windows")]
fn xml_escape(s:&str)->String{s.replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;").replace('"',"&quot;").replace('\'', "&apos;")}
#[cfg(target_os="windows")]
fn schedule_windows(id:i64,at:&str)->Result<(),String>{
    let when=parse_reminder(at)?;
    if when<=Local::now().naive_local(){return Err("התזכורת כבר עברה.".into());}
    let exe=std::env::current_exe().map_err(|e|e.to_string())?;
    let work=exe.parent().unwrap_or_else(||std::path::Path::new("."));
    let user=Command::new("whoami").output().ok().map(|o|String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let user_xml=if user.is_empty(){String::new()}else{format!("<UserId>{}</UserId>",xml_escape(&user))};
    let xml=format!(r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>תזכורת של Hebrew Todo</Description></RegistrationInfo>
<Triggers><TimeTrigger><StartBoundary>{}</StartBoundary><Enabled>true</Enabled></TimeTrigger></Triggers>
<Principals><Principal id="Author">{}<LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><WakeToRun>true</WakeToRun><ExecutionTimeLimit>PT2M</ExecutionTimeLimit><Enabled>true</Enabled></Settings>
<Actions Context="Author"><Exec><Command>{}</Command><Arguments>--reminder-id={}</Arguments><WorkingDirectory>{}</WorkingDirectory></Exec></Actions></Task>"#,
        when.format("%Y-%m-%dT%H:%M:%S"),user_xml,xml_escape(&exe.to_string_lossy()),id,xml_escape(&work.to_string_lossy()));
    let path=std::env::temp_dir().join(format!("hebrew-todo-{id}.xml"));
    let mut bytes=vec![0xFF,0xFE];
    for unit in xml.encode_utf16(){bytes.extend_from_slice(&unit.to_le_bytes());}
    fs::write(&path,bytes).map_err(|e|e.to_string())?;
    let path_text=path.to_string_lossy().to_string();
    let name=format!("HebrewTodo_Reminder_{id}");
    let out=Command::new("schtasks").args(["/Create","/TN",&name,"/XML",&path_text,"/F"]).output().map_err(|e|e.to_string())?;
    let _=fs::remove_file(path);
    if !out.status.success(){return Err(format!("Windows לא תזמן את התזכורת: {}",String::from_utf8_lossy(&out.stderr)));}
    Ok(())
}

fn deliver(app:&AppHandle,id:i64){
    let state=app.state::<Db>();
    let details={
        let c=match state.0.lock(){Ok(c)=>c,Err(_)=>return};
        c.query_row("SELECT t.title,t.description FROM reminders r JOIN tasks t ON t.id=r.task_id WHERE r.id=?1 AND r.fired_at IS NULL AND t.completed_at IS NULL",[id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()
    };
    if let Ok(Some((title,desc)))=details{
        if let Ok(c)=state.0.lock(){
            let _=c.execute("UPDATE reminders SET fired_at=?1 WHERE id=?2 AND fired_at IS NULL",params![now(),id]);
        }
        let body=if desc.trim().is_empty(){"הגיע הזמן לטפל במשימה."}else{desc.as_str()};
        let _=app.notification().builder().title(format!("תזכורת: {title}")).body(body).show();
    }
}

fn deliver_missed(app:&AppHandle){
    let state=app.state::<Db>();
    let ids={
        let c=match state.0.lock(){Ok(c)=>c,Err(_)=>return};
        let stamp=Local::now().format("%Y-%m-%dT%H:%M").to_string();
        let mut s=match c.prepare("SELECT r.id FROM reminders r JOIN tasks t ON t.id=r.task_id WHERE r.fired_at IS NULL AND t.completed_at IS NULL AND r.remind_at<=?1 ORDER BY r.remind_at"){Ok(s)=>s,Err(_)=>return};
        let rows=match s.query_map([stamp],|r|r.get::<_,i64>(0)){Ok(rows)=>rows,Err(_)=>return};
        rows.collect::<Result<Vec<_>,_>>().unwrap_or_default()
    };
    for id in ids{deliver(app,id);}
}

pub fn run(){
    tauri::Builder::default()
      .plugin(tauri_plugin_notification::init())
      .setup(|app|{
        let (connection,dir)=open_db(app)?;
        app.manage(Db(Mutex::new(connection),dir));
        let handle=app.handle().clone();
        if let Some(id)=std::env::args().find_map(|a|a.strip_prefix("--reminder-id=").and_then(|v|v.parse::<i64>().ok())){
            deliver(&handle,id);
            handle.exit(0);
        }else{
            deliver_missed(&handle);
            let _=reschedule_all(&handle.state::<Db>().0);
        }
        Ok(())
      })
      .invoke_handler(tauri::generate_handler![
        list_tasks,list_categories,list_reminders,save_task,delete_task,set_task_completed,
        save_category,delete_category,export_backup,restore_backup,reschedule_reminders
      ])
      .run(tauri::generate_context!())
      .expect("שגיאה בהפעלת Hebrew Todo");
}
