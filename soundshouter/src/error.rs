use rocket::http::Status;
use rocket::response::Responder;
use rocket::{response, Request};
use log::error;

pub enum AppError {
    DBError(String),
    // QueueError(String),
    // NotFoundError(String),
}

impl<'r, 'o: 'r> Responder<'r, 'o> for AppError {
    fn respond_to(self, req: &'r Request<'_>) -> response::Result<'o> {
        match self {
            AppError::DBError(msg) => {
                error!("DB error: {}", msg);
                Status::InternalServerError.respond_to(req)
            },
            // AppError::DBError(_) | AppError::QueueError(_) => Status::InternalServerError.respond_to(req),
            // AppError::NotFoundError(_) => Status::NotFound.respond_to(req),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use rocket::local::blocking::Client;
    use rocket::{get, routes};

    #[get("/fail")]
    fn fail() -> Result<&'static str, AppError> {
        Err(AppError::DBError("boom".to_string()))
    }

    #[test]
    fn db_error_maps_to_500() {
        let c = Client::tracked(rocket::build().mount("/", routes![fail])).unwrap();
        assert_eq!(c.get("/fail").dispatch().status(), Status::InternalServerError);
    }
}
