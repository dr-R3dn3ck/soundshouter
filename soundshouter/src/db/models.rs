use diesel::prelude::*;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Queryable, Selectable, Serialize, ToSchema, Debug, Clone)]
#[diesel(table_name = crate::db::schema::category)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct Category {
    pub id: i32,
    pub name: String
}

#[derive(Insertable, Serialize)]
#[diesel(table_name = crate::db::schema::category)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct NewCategory {
    pub name: String,
}

#[derive(Queryable, Selectable, Serialize, ToSchema, Debug, Clone)]
#[diesel(table_name = crate::db::schema::subcategory)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct SubCategory {
    pub id: i32,
    pub name: String,
    pub category_id: i32,
}

#[derive(Insertable, Serialize)]
#[diesel(table_name = crate::db::schema::subcategory)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct NewSubCategory {
    pub name: String,
    pub category_id: i32,
}

#[derive(Queryable, Selectable, Debug, Serialize)]
#[diesel(table_name = crate::db::schema::sound)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct PSound {
    pub id: i32,
    pub name: String,
    pub path: String,
    pub duration: f32,
    pub play_count: i32,
    pub category_id: Option<i32>,
    pub subcategory_id: Option<i32>
}

#[derive(Queryable, Selectable, Debug, Serialize, ToSchema, Clone)]
#[diesel(table_name = crate::db::schema::sound)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct Sound {
    pub id: i32,
    pub name: String,
    // pub path: String,
    pub duration: f32,
    pub play_count: i32,
    pub category_id: Option<i32>,
    pub subcategory_id: Option<i32>
}

#[derive(Insertable, Debug, Serialize)]
#[diesel(table_name = crate::db::schema::sound)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct NewSound {
    pub name: String,
    pub path: String,
    pub duration: f32,
    pub play_count: i32,
    pub category_id: Option<i32>,
    pub subcategory_id: Option<i32>
}
/// An uploaded sound waiting for approval (not yet in `sound`).
#[derive(Queryable, Selectable, Debug, Serialize, ToSchema, Clone)]
#[diesel(table_name = crate::db::schema::upload)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct Upload {
    pub id: i32,
    pub name: String,
    pub category: String,
    pub subcategory: Option<String>,
    /// file name inside the uploads folder (chosen by the server)
    #[serde(skip)]
    #[schema(ignore)]
    pub file: String,
    pub duration: f32,
    pub size: i32,
    pub created_at: String,
    /// nickname of the uploader (from the web app), if any
    pub uploader: Option<String>,
    /// secret of the uploading browser, only returned once on upload
    #[serde(skip)]
    #[schema(ignore)]
    pub token: Option<String>,
    /// pending, approved or rejected
    pub status: String,
    pub sound_id: Option<i32>,
    pub decided_at: Option<String>,
}

#[derive(Insertable, Debug)]
#[diesel(table_name = crate::db::schema::upload)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct NewUpload {
    pub name: String,
    pub category: String,
    pub subcategory: Option<String>,
    pub file: String,
    pub duration: f32,
    pub size: i32,
    pub uploader: Option<String>,
    pub token: Option<String>,
}

/// A leaderboard row (one per nickname).
#[allow(dead_code)] // id and updated_at are only in the table for inspection
#[derive(Queryable, Selectable, Debug, Clone)]
#[diesel(table_name = crate::db::schema::player)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct Player {
    pub id: i32,
    pub nick: String,
    pub shouts: i32,
    pub jumprun_best: i32,
    pub jumprun_total: i32,
    pub keller_best: i32,
    pub keller_total: i32,
    pub updated_at: String,
}
