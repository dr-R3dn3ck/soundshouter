pub(crate) mod models;
pub(crate) mod schema;

use diesel::sqlite::SqliteConnection;
use diesel::prelude::*;
use dotenvy::dotenv;
use std::env;
use diesel::associations::HasTable;
use rocket_sync_db_pools::database;


#[database("soundshouter")]
pub struct Db(diesel::SqliteConnection);


pub fn establish_connection(uri: Option<&String>) -> SqliteConnection {
    dotenv().ok();

    let database_url = if let Some(dburi) = uri {
        dburi
    }
    else {
        &env::var("DATABASE_URL").expect("DATABASE_URL must be set")
    };
    let mut conn = SqliteConnection::establish(&database_url)
        .unwrap_or_else(|_| panic!("Error connecting to {}", database_url));
    configure_connection(&mut conn).unwrap_or_else(|e| panic!("Error configuring {}: {}", database_url, e));
    conn
}

/// Lets concurrent connections (API, audio player, CLI) wait for a lock instead of
/// failing immediately with "database is locked". WAL allows reads during writes.
/// Rocket's own pool uses the same pragmas (busy_timeout 1000 ms).
pub fn configure_connection(conn: &mut SqliteConnection) -> QueryResult<()> {
    use diesel::connection::SimpleConnection;
    conn.batch_execute("PRAGMA busy_timeout = 5000; PRAGMA journal_mode = WAL;")
}

/// r2d2 hook that applies [`configure_connection`] to every pooled connection.
#[derive(Debug)]
pub struct SqliteCustomizer;

impl diesel::r2d2::CustomizeConnection<SqliteConnection, diesel::r2d2::Error> for SqliteCustomizer {
    fn on_acquire(&self, conn: &mut SqliteConnection) -> Result<(), diesel::r2d2::Error> {
        configure_connection(conn).map_err(diesel::r2d2::Error::QueryError)
    }
}

use crate::db::models::*;
use crate::db::schema::sound::dsl::sound;

pub fn load_all_psounds(db_uri: &String) -> Result<Vec<PSound>, diesel::result::Error> {
    let connection = &mut establish_connection(Some(db_uri));

    sound.select(PSound::as_select())
        .load(connection)
}

pub async fn load_sounds(db: Db, limit: i64, skip: i64) -> Result<Vec<Sound>, diesel::result::Error> {
    use crate::db::schema::sound::dsl::*;

    db.run(move |c| {
        sound.filter(hidden.eq(false))
            .order(id)
            .limit(limit)
            .offset(skip)
            .select(Sound::as_select())
            .load(c)
    }).await
}

pub async fn load_categories(db: Db, limit: i64, skip: i64) -> Result<Vec<Category>, diesel::result::Error> {
    use crate::db::schema::category::dsl::*;

    db.run(move |c| {
        category.order(id)
            .limit(limit)
            .offset(skip)
            .select(Category::as_select())
            .load(c)
    }).await
}

pub async fn load_subcategories(db: Db, limit: i64, skip: i64) -> Result<Vec<SubCategory>, diesel::result::Error> {
    use crate::db::schema::subcategory::dsl::*;

    db.run(move |c| {
        subcategory.order(id)
            .limit(limit)
            .offset(skip)
            .select(SubCategory::as_select())
            .load(c)
    }).await
}

pub fn get_or_create_category(connection: &mut SqliteConnection, cat_name: &str) -> Result<Category, diesel::result::Error> {
    use crate::db::schema::category::dsl::*;

    let result = category.filter(name.eq(cat_name))
        .limit(1)
        .select(Category::as_select())
        .load(connection)?;

    if let Some(cat) = result.first() {
        Ok(cat.clone())
    }
    else {
        let new_category = NewCategory {
            name: cat_name.to_string(),
        };
        diesel::insert_into(category::table())
            .values(&new_category)
            .returning(Category::as_returning())
            .get_result(connection)
    }
}

pub fn get_or_create_subcategory(connection: &mut SqliteConnection, subcat_name: &str, cat_id: i32) -> Result<SubCategory, diesel::result::Error> {
    use crate::db::schema::subcategory::dsl::*;

    let result = subcategory
        .filter(name.eq(subcat_name))
        .filter(category_id.eq(cat_id))
        .limit(1)
        .select(SubCategory::as_select())
        .load(connection)?;

    if let Some(subcat) = result.first() {
        Ok(subcat.clone())
    }
    else {
        let newsub = NewSubCategory {
            name: subcat_name.to_string(),
            category_id: cat_id,
        };
        diesel::insert_into(subcategory::table())
            .values(&newsub)
            .returning(SubCategory::as_returning())
            .get_result(connection)
    }
}

pub fn get_or_create_sound(connection: &mut SqliteConnection, sound_name: &str, spath: &str, sduration: f32, cat_id: Option<i32>, subcat_id: Option<i32>) -> Result<Sound, diesel::result::Error> {
    use crate::db::schema::sound::dsl::*;

    let result = sound
        .filter(name.eq(sound_name))
        .filter(path.eq(spath))
        .limit(1)
        .select(Sound::as_select())
        .load(connection)?;

    if let Some(esound) = result.first() {
        Ok(esound.clone())
    }
    else {
        let newsound = NewSound {
            name: sound_name.to_string(),
            path: spath.to_string(),
            duration: sduration,
            play_count: 0,
            category_id: cat_id,
            subcategory_id: subcat_id,
        };
        let res2 = diesel::insert_into(sound::table())
            .values(&newsound)
            .returning(Sound::as_returning())
            .get_result(connection);

        res2
    }
}

use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};

pub const MIGRATIONS: EmbeddedMigrations = embed_migrations!();

pub fn run_migration(conn: &mut SqliteConnection) {
    conn.run_pending_migrations(MIGRATIONS).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::TestDb;
    use diesel::sql_query;

    #[test]
    fn migration_creates_tables_and_is_idempotent() {
        let db = TestDb::new();
        let c = &mut db.conn();
        run_migration(c); // second run must be a no-op
        for table in ["category", "subcategory", "sound"] {
            sql_query(format!("SELECT * FROM {} LIMIT 1", table)).execute(c)
                .unwrap_or_else(|e| panic!("table {} missing: {}", table, e));
        }
    }

    #[test]
    fn establish_connection_uses_given_uri() {
        let db = TestDb::new();
        let c = &mut establish_connection(Some(&db.uri));
        assert!(sql_query("SELECT 1").execute(c).is_ok());
    }

    #[test]
    fn get_or_create_category_is_idempotent() {
        let db = TestDb::new();
        let c = &mut db.conn();
        let a = get_or_create_category(c, "Movies").unwrap();
        let b = get_or_create_category(c, "Movies").unwrap();
        let other = get_or_create_category(c, "Games").unwrap();
        assert_eq!(a.id, b.id);
        assert_eq!(a.name, "Movies");
        assert_ne!(a.id, other.id);
    }

    #[test]
    fn get_or_create_subcategory_is_idempotent_per_category() {
        let db = TestDb::new();
        let c = &mut db.conn();
        let cat = get_or_create_category(c, "Movies").unwrap();
        let a = get_or_create_subcategory(c, "StarWars", cat.id).unwrap();
        let b = get_or_create_subcategory(c, "StarWars", cat.id).unwrap();
        assert_eq!(a.id, b.id);
        assert_eq!(a.category_id, cat.id);
    }

    /// Used to fail: `subcategory.name` was UNIQUE across all categories.
    #[test]
    fn same_subcategory_name_in_two_categories() {
        let db = TestDb::new();
        let c = &mut db.conn();
        let movies = get_or_create_category(c, "Movies").unwrap();
        let music = get_or_create_category(c, "Music").unwrap();
        let a = get_or_create_subcategory(c, "Classics", movies.id).unwrap();
        let b = get_or_create_subcategory(c, "Classics", music.id).expect("second Classics");
        assert_ne!(a.id, b.id);
    }

    #[test]
    fn subcategory_name_still_unique_within_category() {
        use crate::db::models::NewSubCategory;
        let db = TestDb::new();
        let c = &mut db.conn();
        let movies = get_or_create_category(c, "Movies").unwrap();
        get_or_create_subcategory(c, "Classics", movies.id).unwrap();
        let dup = NewSubCategory { name: "Classics".to_string(), category_id: movies.id };
        assert!(diesel::insert_into(crate::db::schema::subcategory::table).values(&dup).execute(c).is_err());
    }

    /// Upgrading an existing database keeps categories, subcategories (with their ids)
    /// and the sounds pointing at them.
    #[test]
    fn subcategory_migration_keeps_existing_data() {
        use diesel_migrations::MigrationHarness;
        let db = TestDb::unmigrated();
        let c = &mut db.conn();
        c.run_next_migration(MIGRATIONS).unwrap(); // only the initial schema
        let movies = get_or_create_category(c, "Movies").unwrap();
        let games = get_or_create_category(c, "Games").unwrap();
        let sw = get_or_create_subcategory(c, "StarWars", movies.id).unwrap();
        let doom = get_or_create_subcategory(c, "Doom", games.id).unwrap();
        let s = get_or_create_sound(c, "vader", "Movies/StarWars/vader.wav", 1.0, Some(movies.id), Some(sw.id)).unwrap();
        // old schema: same name in another category is rejected
        assert!(get_or_create_subcategory(c, "StarWars", games.id).is_err());

        run_migration(c);

        let subs: Vec<SubCategory> = crate::db::schema::subcategory::table
            .select(SubCategory::as_select()).order(crate::db::schema::subcategory::id).load(c).unwrap();
        assert_eq!(subs.iter().map(|x| (x.id, x.name.as_str(), x.category_id)).collect::<Vec<_>>(),
                   vec![(sw.id, "StarWars", movies.id), (doom.id, "Doom", games.id)]);
        let all = load_all_psounds(&db.uri).unwrap();
        assert_eq!((all[0].id, all[0].subcategory_id), (s.id, Some(sw.id)));
        // new schema: allowed now
        get_or_create_subcategory(c, "StarWars", games.id).unwrap();
    }

    #[test]
    fn get_or_create_sound_is_idempotent_and_keys_on_name_and_path() {
        let db = TestDb::new();
        let c = &mut db.conn();
        let cat = get_or_create_category(c, "Movies").unwrap();
        let a = get_or_create_sound(c, "hello", "Movies/hello.wav", 1.5, Some(cat.id), None).unwrap();
        let b = get_or_create_sound(c, "hello", "Movies/hello.wav", 9.9, None, None).unwrap();
        assert_eq!(a.id, b.id);
        assert_eq!(b.duration, 1.5, "existing entry is returned unchanged");
        assert_eq!(a.play_count, 0);
        assert_eq!(a.category_id, Some(cat.id));

        let other = get_or_create_sound(c, "hello", "Games/hello.wav", 2.0, None, None).unwrap();
        assert_ne!(a.id, other.id);
        // path is unique: same path with a different name is rejected
        assert!(get_or_create_sound(c, "renamed", "Movies/hello.wav", 1.0, None, None).is_err());
    }

    #[test]
    fn load_all_psounds_returns_paths() {
        let db = TestDb::new();
        db.seed(3);
        let all = load_all_psounds(&db.uri).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].name, "sound_01");
        assert_eq!(all[0].path, "cat/sound_01.wav");
        assert_eq!(all[2].duration, 3.0);
    }

    /// A writer waits for another writer's lock instead of failing with
    /// "database is locked" (this used to happen between API, player and CLI).
    #[test]
    fn concurrent_writer_waits_for_lock() {
        use diesel::connection::SimpleConnection;
        let db = TestDb::new();
        db.seed(1);
        let mut holder = db.conn();
        holder.batch_execute("BEGIN IMMEDIATE; UPDATE sound SET play_count = play_count + 1;").unwrap();

        let uri = db.uri.clone();
        let writer = std::thread::spawn(move || {
            let c = &mut establish_connection(Some(&uri));
            sql_query("UPDATE sound SET play_count = play_count + 1").execute(c)
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        holder.batch_execute("COMMIT;").unwrap();
        writer.join().unwrap().expect("second writer must wait, not fail");

        let all = load_all_psounds(&db.uri).unwrap();
        assert_eq!(all[0].play_count, 2);
    }

    #[test]
    fn pooled_connections_get_busy_timeout() {
        use diesel::r2d2::{ConnectionManager, Pool};
        #[derive(QueryableByName)]
        struct Timeout { #[diesel(sql_type = diesel::sql_types::Integer)] timeout: i32 }
        let db = TestDb::new();
        let pool = Pool::builder().max_size(1).connection_customizer(Box::new(SqliteCustomizer))
            .build(ConnectionManager::<SqliteConnection>::new(&db.uri)).unwrap();
        let t: Timeout = sql_query("PRAGMA busy_timeout").get_result(&mut pool.get().unwrap()).unwrap();
        assert_eq!(t.timeout, 5000);
    }

    #[test]
    fn load_all_psounds_fails_without_schema() {
        let db = TestDb::unmigrated();
        assert!(load_all_psounds(&db.uri).is_err());
    }
}
