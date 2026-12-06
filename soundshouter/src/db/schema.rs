// @generated automatically by Diesel CLI.

diesel::table! {
    category (id) {
        id -> Integer,
        name -> Text,
    }
}

diesel::table! {
    sound (id) {
        id -> Integer,
        name -> Text,
        path -> Text,
        duration -> Float,
        play_count -> Integer,
        category_id -> Nullable<Integer>,
        subcategory_id -> Nullable<Integer>,
        hidden -> Bool,
        original -> Nullable<Text>,
    }
}

diesel::table! {
    subcategory (id) {
        id -> Integer,
        category_id -> Integer,
        name -> Text,
    }
}

diesel::table! {
    upload (id) {
        id -> Integer,
        name -> Text,
        category -> Text,
        subcategory -> Nullable<Text>,
        file -> Text,
        duration -> Float,
        size -> Integer,
        created_at -> Text,
        uploader -> Nullable<Text>,
        token -> Nullable<Text>,
        status -> Text,
        sound_id -> Nullable<Integer>,
        decided_at -> Nullable<Text>,
    }
}

diesel::table! {
    player (id) {
        id -> Integer,
        nick -> Text,
        shouts -> Integer,
        jumprun_best -> Integer,
        jumprun_total -> Integer,
        keller_best -> Integer,
        keller_total -> Integer,
        updated_at -> Text,
    }
}

diesel::joinable!(sound -> category (category_id));
diesel::joinable!(sound -> subcategory (subcategory_id));
diesel::joinable!(subcategory -> category (category_id));

diesel::allow_tables_to_appear_in_same_query!(
    category,
    player,
    sound,
    subcategory,
    upload,
);
