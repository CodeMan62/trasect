mod db;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    routing::{get, post},
    Router,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

use db::database::Database;

#[derive(Clone)]
struct AppState {
    db: Arc<Database>,
}

#[derive(Deserialize)]
struct CreateAccountRequest {
    business_id: String,
    currency: Option<String>,
}

#[derive(Serialize)]
struct AccountResponse {
    id: String,
    business_id: String,
    balance: String,
    currency: String,
}

#[derive(Deserialize)]
struct CreateTransactionRequest {
    transaction_type: String, // "credit", "debit", "transfer"
    amount: String,
    currency: Option<String>,
    source_account_id: Option<String>,
    destination_account_id: Option<String>,
    description: Option<String>,
    reference: Option<String>,
}

#[derive(Serialize)]
struct TransactionResponse {
    id: String,
    transaction_type: String,
    amount: String,
    currency: String,
    status: String,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: String,
}

async fn create_account(
    State(state): State<AppState>,
    Json(payload): Json<CreateAccountRequest>,
) -> Result<Json<AccountResponse>, (StatusCode, Json<ErrorResponse>)> {
    let currency = payload.currency.unwrap_or_else(|| "USD".to_string());
    
    let result = sqlx::query_as::<_, (Uuid, String, i64, String)>(
        "INSERT INTO accounts (business_id, currency) VALUES ($1, $2) RETURNING id, business_id, balance, currency"
    )
    .bind(payload.business_id.clone())
    .bind(currency.clone())
    .fetch_one(state.db.pool())
    .await;

    match result {
        Ok((id, business_id, balance, currency)) => Ok(Json(AccountResponse {
            id: id.to_string(),
            business_id,
            balance: balance.to_string(),
            currency,
        })),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: format!("Failed to create account: {}", e),
            }),
        )),
    }
}

async fn get_account(
    State(state): State<AppState>,
    Path(account_id): Path<String>,
) -> Result<Json<AccountResponse>, (StatusCode, Json<ErrorResponse>)> {
    let uuid = Uuid::parse_str(&account_id).map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "Invalid account ID format".to_string(),
            }),
        )
    })?;

    let result = sqlx::query_as::<_, (Uuid, String, i64, String)>(
        "SELECT id, business_id, balance, currency FROM accounts WHERE id = $1"
    )
    .bind(uuid)
    .fetch_optional(state.db.pool())
    .await;

    match result {
        Ok(Some((id, business_id, balance, currency))) => Ok(Json(AccountResponse {
            id: id.to_string(),
            business_id,
            balance: balance.to_string(),
            currency,
        })),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "Account not found".to_string(),
            }),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: format!("Database error: {}", e),
            }),
        )),
    }
}

async fn create_transaction(
    State(state): State<AppState>,
    Json(payload): Json<CreateTransactionRequest>,
) -> Result<Json<TransactionResponse>, (StatusCode, Json<ErrorResponse>)> {
    let amount: i64 = payload.amount.parse().map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "Invalid amount format".to_string(),
            }),
        )
    })?;

    let currency = payload.currency.unwrap_or_else(|| "USD".to_string());
    
    let source_account_id = if let Some(id) = payload.source_account_id {
        Some(Uuid::parse_str(&id).map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: "Invalid source account ID format".to_string(),
                }),
            )
        })?)
    } else {
        None
    };

    let destination_account_id = if let Some(id) = payload.destination_account_id {
        Some(Uuid::parse_str(&id).map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: "Invalid destination account ID format".to_string(),
                }),
            )
        })?)
    } else {
        None
    };

    // Start a database transaction for atomicity
    let mut tx = state.db.pool().begin().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: format!("Failed to begin transaction: {}", e),
            }),
        )
    })?;

    // Update account balances based on transaction type
    match payload.transaction_type.as_str() {
        "credit" => {
            if let Some(dest_id) = destination_account_id {
                sqlx::query(
                    "UPDATE accounts SET balance = balance + $1 WHERE id = $2"
                )
                .bind(amount)
                .bind(dest_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(ErrorResponse {
                            error: format!("Failed to credit account: {}", e),
                        }),
                    )
                })?;
            } else {
                return Err((
                    StatusCode::BAD_REQUEST,
                    Json(ErrorResponse {
                        error: "Credit transaction requires destination account".to_string(),
                    }),
                ));
            }
        }
        "debit" => {
            if let Some(src_id) = source_account_id {
                let result = sqlx::query(
                    "UPDATE accounts SET balance = balance - $1 WHERE id = $2 AND balance >= $1"
                )
                .bind(amount)
                .bind(src_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(ErrorResponse {
                            error: format!("Failed to debit account: {}", e),
                        }),
                    )
                })?;

                if result.rows_affected() == 0 {
                    return Err((
                        StatusCode::BAD_REQUEST,
                        Json(ErrorResponse {
                            error: "Insufficient balance".to_string(),
                        }),
                    ));
                }
            } else {
                return Err((
                    StatusCode::BAD_REQUEST,
                    Json(ErrorResponse {
                        error: "Debit transaction requires source account".to_string(),
                    }),
                ));
            }
        }
        "transfer" => {
            if let (Some(src_id), Some(dest_id)) = (source_account_id, destination_account_id) {
                // Debit from source
                let result = sqlx::query(
                    "UPDATE accounts SET balance = balance - $1 WHERE id = $2 AND balance >= $1"
                )
                .bind(amount)
                .bind(src_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(ErrorResponse {
                            error: format!("Failed to debit source account: {}", e),
                        }),
                    )
                })?;

                if result.rows_affected() == 0 {
                    return Err((
                        StatusCode::BAD_REQUEST,
                        Json(ErrorResponse {
                            error: "Insufficient balance in source account".to_string(),
                        }),
                    ));
                }

                // Credit to destination
                sqlx::query(
                    "UPDATE accounts SET balance = balance + $1 WHERE id = $2"
                )
                .bind(amount)
                .bind(dest_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(ErrorResponse {
                            error: format!("Failed to credit destination account: {}", e),
                        }),
                    )
                })?;
            } else {
                return Err((
                    StatusCode::BAD_REQUEST,
                    Json(ErrorResponse {
                        error: "Transfer transaction requires both source and destination accounts".to_string(),
                    }),
                ));
            }
        }
        _ => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: "Invalid transaction type. Must be 'credit', 'debit', or 'transfer'".to_string(),
                }),
            ));
        }
    }

    // Create transaction record
    let transaction_result = sqlx::query_as::<_, (Uuid, String, i64, String, String)>(
        "INSERT INTO transactions (transaction_type, amount, currency, source_account_id, destination_account_id, description, reference) 
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id, transaction_type, amount, currency, status"
    )
    .bind(payload.transaction_type.clone())
    .bind(amount)
    .bind(currency.clone())
    .bind(source_account_id)
    .bind(destination_account_id)
    .bind(payload.description.clone())
    .bind(payload.reference.clone())
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: format!("Failed to create transaction record: {}", e),
            }),
        )
    })?;

    // Commit the transaction
    tx.commit().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: format!("Failed to commit transaction: {}", e),
            }),
        )
    })?;

    Ok(Json(TransactionResponse {
        id: transaction_result.0.to_string(),
        transaction_type: transaction_result.1,
        amount: transaction_result.2.to_string(),
        currency: transaction_result.3,
        status: transaction_result.4,
    }))
}

async fn health_check() -> &'static str {
    "OK"
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Load environment variables
    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:password@localhost:5432/transaction_service".to_string());

    // Initialize database
    let db = Database::new(&database_url).await?;
    let state = AppState {
        db: Arc::new(db),
    };

    // Build our application with routes
    let app = Router::new()
        .route("/health", get(health_check))
        .route("/accounts", post(create_account))
        .route("/accounts/:id", get(get_account))
        .route("/transactions", post(create_transaction))
        .with_state(state);

    println!("Starting server on http://0.0.0.0:8080");
    
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    axum::serve(listener, app).await?;

    Ok(())
}