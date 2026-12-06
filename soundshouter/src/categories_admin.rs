//! Admin: manage categories and subcategories.
//!
//! Rename (names stay unique, case does not matter: categories overall, subcategories
//! per category), move a subcategory to another category (its sounds move along),
//! delete empty ones, merge one category into another. Every change is announced to
//! all browsers (`sounds` event with change "categories"). Needs `X-Admin-Secret`.

use diesel::prelude::*;
use rocket::http::Status;
use rocket::serde::json::Json;
use rocket::serde::{Deserialize, Serialize};
use rocket::{delete, get, patch, post, State};
use utoipa::ToSchema;

use crate::db::schema::{category, sound, subcategory};
use crate::db::Db;
use crate::events::Events;
use crate::uploads::{clean_name, Admin, UploadError};

#[derive(Serialize, ToSchema, Debug)]
pub struct SubOverview {
    pub id: i32,
    pub name: String,
    /// number of sounds (withdrawn ones included)
    pub sounds: i64,
}

#[derive(Serialize, ToSchema, Debug)]
pub struct CategoryOverview {
    pub id: i32,
    pub name: String,
    pub sounds: i64,
    pub subcategories: Vec<SubOverview>,
}

fn internal<E: std::fmt::Display>(e: E) -> UploadError { UploadError::Internal(e.to_string()) }

fn overview(c: &mut SqliteConnection) -> QueryResult<Vec<CategoryOverview>> {
    let cats: Vec<(i32, String)> = category::table.order(category::name.asc()).select((category::id, category::name)).load(c)?;
    let subs: Vec<(i32, i32, String)> = subcategory::table.order(subcategory::name.asc())
        .select((subcategory::id, subcategory::category_id, subcategory::name)).load(c)?;
    let snd: Vec<(Option<i32>, Option<i32>)> = sound::table.select((sound::category_id, sound::subcategory_id)).load(c)?;
    Ok(cats.into_iter().map(|(id, name)| CategoryOverview {
        id,
        name,
        sounds: snd.iter().filter(|s| s.0 == Some(id)).count() as i64,
        subcategories: subs.iter().filter(|s| s.1 == id).map(|s| SubOverview {
            id: s.0, name: s.2.clone(), sounds: snd.iter().filter(|x| x.1 == Some(s.0)).count() as i64,
        }).collect(),
    }).collect())
}

#[utoipa::path(get, path = "/api/v1/admin/categories",
    responses((status = 200, description = "Categories with subcategories and sound counts", body = Vec<CategoryOverview>),
              (status = 401, description = "Wrong secret")),
    security(("admin_secret" = [])))]
#[get("/admin/categories")]
pub async fn list_categories(_admin: Admin, db: Db) -> Result<Json<Vec<CategoryOverview>>, UploadError> {
    db.run(overview).await.map(Json).map_err(internal)
}

#[derive(Deserialize, ToSchema)]
pub struct Rename {
    pub name: String,
}

/// Changes of a subcategory: new name and/or another category.
#[derive(Deserialize, ToSchema)]
pub struct SubChange {
    pub name: Option<String>,
    pub category_id: Option<i32>,
}

#[derive(Deserialize, ToSchema)]
pub struct Merge {
    /// the category that takes over sounds and subcategories
    pub into: i32,
}

fn conflict(msg: &str) -> UploadError { UploadError::Conflict(msg.to_string()) }

#[utoipa::path(patch, path = "/api/v1/admin/categories/{id}", params(("id" = i32, Path, description = "category id")),
    request_body = Rename,
    responses((status = 204, description = "Renamed"), (status = 404, description = "Unknown category"),
              (status = 409, description = "Name already taken"), (status = 422, description = "Invalid name")),
    security(("admin_secret" = [])))]
#[patch("/admin/categories/<cat_id>", data = "<req>")]
pub async fn rename_category(_admin: Admin, db: Db, events: &State<Events>, cat_id: i32, req: Json<Rename>) -> Result<Status, UploadError> {
    let new = clean_name(&req.name, "Name", true)?.unwrap();
    db.run(move |c| -> Result<(), UploadError> {
        let names: Vec<(i32, String)> = category::table.select((category::id, category::name)).load(c).map_err(internal)?;
        if !names.iter().any(|(id, _)| *id == cat_id) { return Err(UploadError::NotFound); }
        if names.iter().any(|(id, n)| *id != cat_id && n.to_lowercase() == new.to_lowercase()) {
            return Err(conflict("Es gibt schon eine Kategorie mit diesem Namen. Zusammenführen?"));
        }
        diesel::update(category::table.find(cat_id)).set(category::name.eq(&new)).execute(c).map_err(internal)?;
        Ok(())
    }).await?;
    events.changed(0, "categories");
    Ok(Status::NoContent)
}

#[utoipa::path(delete, path = "/api/v1/admin/categories/{id}", params(("id" = i32, Path, description = "category id")),
    responses((status = 204, description = "Deleted (with its empty subcategories)"), (status = 404, description = "Unknown category"),
              (status = 409, description = "Still has sounds")),
    security(("admin_secret" = [])))]
#[delete("/admin/categories/<cat_id>")]
pub async fn delete_category(_admin: Admin, db: Db, events: &State<Events>, cat_id: i32) -> Result<Status, UploadError> {
    db.run(move |c| -> Result<(), UploadError> {
        let exists: i64 = category::table.find(cat_id).count().get_result(c).map_err(internal)?;
        if exists == 0 { return Err(UploadError::NotFound); }
        let used: i64 = sound::table.filter(sound::category_id.eq(cat_id)).count().get_result(c).map_err(internal)?;
        if used > 0 { return Err(conflict("Die Kategorie hat noch Sounds.")); }
        c.transaction(|c| {
            diesel::delete(subcategory::table.filter(subcategory::category_id.eq(cat_id))).execute(c)?;
            diesel::delete(category::table.find(cat_id)).execute(c)
        }).map_err(internal)?;
        Ok(())
    }).await?;
    events.changed(0, "categories");
    Ok(Status::NoContent)
}

#[utoipa::path(post, path = "/api/v1/admin/categories/{id}/merge", params(("id" = i32, Path, description = "category that disappears")),
    request_body = Merge,
    responses((status = 204, description = "Merged: sounds and subcategories moved, the category is gone"),
              (status = 404, description = "Unknown category"), (status = 422, description = "Same category")),
    security(("admin_secret" = [])))]
#[post("/admin/categories/<cat_id>/merge", data = "<req>")]
pub async fn merge_category(_admin: Admin, db: Db, events: &State<Events>, cat_id: i32, req: Json<Merge>) -> Result<Status, UploadError> {
    let into = req.into;
    if into == cat_id { return Err(UploadError::Invalid("Eine Kategorie kann nicht mit sich selbst zusammengeführt werden.".into())); }
    db.run(move |c| -> Result<(), UploadError> {
        let n: i64 = category::table.filter(category::id.eq_any([cat_id, into])).count().get_result(c).map_err(internal)?;
        if n < 2 { return Err(UploadError::NotFound); }
        c.transaction(|c| {
            let subs: Vec<(i32, String)> = subcategory::table.filter(subcategory::category_id.eq(cat_id))
                .select((subcategory::id, subcategory::name)).load(c)?;
            for (sub_id, sub_name) in subs {
                let same: Option<i32> = subcategory::table.filter(subcategory::category_id.eq(into))
                    .filter(subcategory::name.eq(&sub_name)).select(subcategory::id).first(c).optional()?;
                match same {
                    Some(target) => {
                        diesel::update(sound::table.filter(sound::subcategory_id.eq(sub_id))).set(sound::subcategory_id.eq(Some(target))).execute(c)?;
                        diesel::delete(subcategory::table.find(sub_id)).execute(c)?;
                    }
                    None => { diesel::update(subcategory::table.find(sub_id)).set(subcategory::category_id.eq(into)).execute(c)?; }
                }
            }
            diesel::update(sound::table.filter(sound::category_id.eq(cat_id))).set(sound::category_id.eq(Some(into))).execute(c)?;
            diesel::delete(category::table.find(cat_id)).execute(c)
        }).map_err(internal)?;
        Ok(())
    }).await?;
    events.changed(0, "categories");
    Ok(Status::NoContent)
}

#[utoipa::path(patch, path = "/api/v1/admin/subcategories/{id}", params(("id" = i32, Path, description = "subcategory id")),
    request_body = SubChange,
    responses((status = 204, description = "Renamed and/or moved (its sounds move along)"), (status = 404, description = "Unknown subcategory or category"),
              (status = 409, description = "The category already has a subcategory with this name")),
    security(("admin_secret" = [])))]
#[patch("/admin/subcategories/<sub_id>", data = "<req>")]
pub async fn change_subcategory(_admin: Admin, db: Db, events: &State<Events>, sub_id: i32, req: Json<SubChange>) -> Result<Status, UploadError> {
    let new_name = match &req.name { Some(n) => clean_name(n, "Name", true)?, None => None };
    let new_cat = req.category_id;
    db.run(move |c| -> Result<(), UploadError> {
        let (cur_cat, cur_name): (i32, String) = subcategory::table.find(sub_id).select((subcategory::category_id, subcategory::name))
            .first(c).optional().map_err(internal)?.ok_or(UploadError::NotFound)?;
        let target_cat = new_cat.unwrap_or(cur_cat);
        let target_name = new_name.unwrap_or(cur_name);
        let cat_exists: i64 = category::table.find(target_cat).count().get_result(c).map_err(internal)?;
        if cat_exists == 0 { return Err(UploadError::NotFound); }
        let others: Vec<String> = subcategory::table.filter(subcategory::category_id.eq(target_cat)).filter(subcategory::id.ne(sub_id))
            .select(subcategory::name).load(c).map_err(internal)?;
        if others.iter().any(|n| n.to_lowercase() == target_name.to_lowercase()) {
            return Err(conflict("In dieser Kategorie gibt es schon eine Unterkategorie mit diesem Namen."));
        }
        c.transaction(|c| {
            diesel::update(subcategory::table.find(sub_id))
                .set((subcategory::name.eq(&target_name), subcategory::category_id.eq(target_cat))).execute(c)?;
            diesel::update(sound::table.filter(sound::subcategory_id.eq(sub_id))).set(sound::category_id.eq(Some(target_cat))).execute(c)
        }).map_err(internal)?;
        Ok(())
    }).await?;
    events.changed(0, "categories");
    Ok(Status::NoContent)
}

#[utoipa::path(delete, path = "/api/v1/admin/subcategories/{id}", params(("id" = i32, Path, description = "subcategory id")),
    responses((status = 204, description = "Deleted"), (status = 404, description = "Unknown subcategory"), (status = 409, description = "Still has sounds")),
    security(("admin_secret" = [])))]
#[delete("/admin/subcategories/<sub_id>")]
pub async fn delete_subcategory(_admin: Admin, db: Db, events: &State<Events>, sub_id: i32) -> Result<Status, UploadError> {
    db.run(move |c| -> Result<(), UploadError> {
        let exists: i64 = subcategory::table.find(sub_id).count().get_result(c).map_err(internal)?;
        if exists == 0 { return Err(UploadError::NotFound); }
        let used: i64 = sound::table.filter(sound::subcategory_id.eq(sub_id)).count().get_result(c).map_err(internal)?;
        if used > 0 { return Err(conflict("Die Unterkategorie hat noch Sounds.")); }
        diesel::delete(subcategory::table.find(sub_id)).execute(c).map_err(internal)?;
        Ok(())
    }).await?;
    events.changed(0, "categories");
    Ok(Status::NoContent)
}

#[cfg(test)]
mod tests {
    use crate::db::{get_or_create_category, get_or_create_sound, get_or_create_subcategory};
    use crate::test_util::{test_config, TestDb, TEST_ADMIN_SECRET};
    use rocket::http::{ContentType, Header, Status};
    use rocket::local::blocking::Client;
    use serde_json::Value;

    struct Env { _db: TestDb, c: Client, movies: i32, games: i32, starwars: i32, empty_sub: i32, empty_cat: i32 }

    fn env() -> Env {
        let db = TestDb::new();
        let c = &mut db.conn();
        let movies = get_or_create_category(c, "Movies").unwrap().id;
        let games = get_or_create_category(c, "Games").unwrap().id;
        let empty_cat = get_or_create_category(c, "Leer").unwrap().id;
        let starwars = get_or_create_subcategory(c, "StarWars", movies).unwrap().id;
        let empty_sub = get_or_create_subcategory(c, "Nichts", movies).unwrap().id;
        get_or_create_subcategory(c, "StarWars", games).unwrap();
        get_or_create_sound(c, "vader", "m/vader.wav", 1.0, Some(movies), Some(starwars)).unwrap();
        get_or_create_sound(c, "intro", "m/intro.wav", 1.0, Some(movies), None).unwrap();
        get_or_create_sound(c, "coin", "g/coin.wav", 1.0, Some(games), None).unwrap();
        let conf = test_config(&db.uri, db.dir.path().join("sounds"), 1, "t");
        let figment = rocket::Config::figment().merge(("databases.soundshouter.url", db.uri.as_str())).merge(("log_level", "off"));
        let client = Client::tracked(crate::api::build_rocket(figment, conf)).unwrap();
        Env { _db: db, c: client, movies, games, starwars, empty_sub, empty_cat }
    }
    fn admin() -> Header<'static> { Header::new(crate::uploads::ADMIN_HEADER, TEST_ADMIN_SECRET) }
    fn json(c: &Client, uri: &str) -> Value { c.get(uri.to_string()).header(admin()).dispatch().into_json().unwrap() }
    fn send(c: &Client, method: &str, uri: String, body: &str) -> Status {
        let r = match method {
            "patch" => c.patch(uri), "post" => c.post(uri), _ => c.delete(uri),
        };
        r.header(admin()).header(ContentType::JSON).body(body.to_string()).dispatch().status()
    }
    fn sound_cat(c: &Client, name: &str) -> (i64, Option<i64>) {
        let v: Value = c.get("/api/v1/sounds").dispatch().into_json().unwrap();
        let s = v.as_array().unwrap().iter().find(|s| s["name"] == name).unwrap().clone();
        (s["category_id"].as_i64().unwrap(), s["subcategory_id"].as_i64())
    }

    #[test]
    fn needs_the_secret() {
        let e = env();
        assert_eq!(e.c.get("/api/v1/admin/categories").dispatch().status(), Status::Unauthorized);
        assert_eq!(e.c.delete(format!("/api/v1/admin/categories/{}", e.empty_cat)).dispatch().status(), Status::Unauthorized);
        assert_eq!(e.c.patch(format!("/api/v1/admin/subcategories/{}", e.starwars)).header(ContentType::JSON).body("{}").dispatch().status(), Status::Unauthorized);
    }

    #[test]
    fn overview_counts_sounds() {
        let e = env();
        let v = json(&e.c, "/api/v1/admin/categories");
        let movies = v.as_array().unwrap().iter().find(|c| c["name"] == "Movies").unwrap();
        assert_eq!(movies["sounds"], 2);
        assert_eq!(movies["subcategories"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn rename_with_conflict() {
        let e = env();
        assert_eq!(send(&e.c, "patch", format!("/api/v1/admin/categories/{}", e.movies), r#"{"name":"games"}"#), Status::Conflict);
        assert_eq!(send(&e.c, "patch", format!("/api/v1/admin/categories/{}", e.movies), r#"{"name":"Filme"}"#), Status::NoContent);
        let cats: Value = e.c.get("/api/v1/categories").dispatch().into_json().unwrap();
        assert!(cats.as_array().unwrap().iter().any(|c| c["name"] == "Filme"));
        assert_eq!(send(&e.c, "patch", format!("/api/v1/admin/subcategories/{}", e.empty_sub), r#"{"name":"starwars"}"#), Status::Conflict);
        assert_eq!(send(&e.c, "patch", format!("/api/v1/admin/categories/999"), r#"{"name":"X"}"#), Status::NotFound);
    }

    #[test]
    fn moving_a_subcategory_moves_its_sounds() {
        let e = env();
        // Games already has a StarWars
        assert_eq!(send(&e.c, "patch", format!("/api/v1/admin/subcategories/{}", e.starwars), &format!(r#"{{"category_id":{}}}"#, e.games)), Status::Conflict);
        assert_eq!(send(&e.c, "patch", format!("/api/v1/admin/subcategories/{}", e.starwars),
                        &format!(r#"{{"category_id":{},"name":"Krieg der Sterne"}}"#, e.games)), Status::NoContent);
        assert_eq!(sound_cat(&e.c, "vader"), (e.games as i64, Some(e.starwars as i64)));
    }

    #[test]
    fn delete_only_when_empty_and_merge() {
        let e = env();
        assert_eq!(send(&e.c, "delete", format!("/api/v1/admin/subcategories/{}", e.starwars), ""), Status::Conflict);
        assert_eq!(send(&e.c, "delete", format!("/api/v1/admin/subcategories/{}", e.empty_sub), ""), Status::NoContent);
        assert_eq!(send(&e.c, "delete", format!("/api/v1/admin/categories/{}", e.movies), ""), Status::Conflict);
        assert_eq!(send(&e.c, "delete", format!("/api/v1/admin/categories/{}", e.empty_cat), ""), Status::NoContent);
        // merge Movies into Games: StarWars meets StarWars
        assert_eq!(send(&e.c, "post", format!("/api/v1/admin/categories/{}/merge", e.movies), &format!(r#"{{"into":{}}}"#, e.movies)), Status::UnprocessableEntity);
        assert_eq!(send(&e.c, "post", format!("/api/v1/admin/categories/{}/merge", e.movies), &format!(r#"{{"into":{}}}"#, e.games)), Status::NoContent);
        let v = json(&e.c, "/api/v1/admin/categories");
        let names: Vec<&str> = v.as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["Games"]);
        assert_eq!(v[0]["sounds"], 3);
        assert_eq!(v[0]["subcategories"].as_array().unwrap().len(), 1, "the two StarWars became one");
        assert_eq!(v[0]["subcategories"][0]["sounds"], 1);
    }

    #[test]
    fn changes_are_announced() {
        let e = env();
        let mut rx = e.c.rocket().state::<crate::events::Events>().unwrap().subscribe_changes();
        send(&e.c, "patch", format!("/api/v1/admin/categories/{}", e.movies), r#"{"name":"Filme"}"#);
        assert_eq!(rx.try_recv().unwrap().change, "categories");
    }
}
