# Transaction Service Design

## Overview

A Rust-based transaction processing service built with Axum and PostgreSQL that handles account management and atomic transaction processing.

## Assignment Requirements Status

### ✅ Completed Features
- **Accounts**: Create accounts for businesses and check balances
- **Transactions**: Record credit, debit, transfer transactions with atomic balance updates
- **Database**: PostgreSQL persistence with proper schema and migrations
- **API Documentation**: Clear API documentation in README
- **Docker Compose**: One-command local setup with `docker-compose up`

### ❌ Missing Features (TODO)
- **API Authentication**: No API key authentication implemented
- **Webhooks**: No webhook system for transaction notifications
- **Idempotency**: No idempotency key support
- **Rate Limiting**: No rate limiting per API key
- **OpenTelemetry**: No observability integration

## Current Architecture

### Database Schema

**accounts table**
```sql
CREATE TABLE accounts (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id TEXT NOT NULL UNIQUE,
    balance BIGINT NOT NULL DEFAULT 0,  -- stored in cents to avoid floating point issues
    currency VARCHAR(3) NOT NULL DEFAULT 'USD',
    created_at TIMESTAMP WITH TIME ZONE DEFAULT NOW()
);
```

**transactions table**
```sql
CREATE TABLE transactions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    transaction_type VARCHAR(20) NOT NULL,
    amount BIGINT NOT NULL CHECK (amount > 0),  -- stored in cents
    source_account_id UUID REFERENCES accounts(id),
    destination_account_id UUID REFERENCES accounts(id),
    description TEXT,
    reference VARCHAR(100),
    status VARCHAR(20) NOT NULL DEFAULT 'pending',
    currency VARCHAR(3) NOT NULL DEFAULT 'USD',
    created_at TIMESTAMP WITH TIME ZONE DEFAULT NOW()
);
```

### API Endpoints

| Method | Endpoint | Description | Status |
|--------|----------|-------------|---------|
| GET | `/health` | Health check | ✅ Working |
| POST | `/accounts` | Create account | ✅ Working |
| GET | `/accounts/{id}` | Get account details | ✅ Working |
| POST | `/transactions` | Process transaction | ✅ Working |

### Transaction Types

1. **Credit**: Adds money to an account (external deposit)
2. **Debit**: Removes money from an account (external withdrawal)
3. **Transfer**: Moves money between two accounts atomically

## Current Implementation Details

### Technology Stack
- **Framework**: Axum (async Rust web framework)
- **Database**: PostgreSQL with SQLx for async queries
- **Serialization**: Serde for JSON handling
- **UUID**: For account and transaction IDs
- **Docker**: PostgreSQL container with Docker Compose

### Key Design Decisions

**1. Integer-based Amounts**
- Store amounts as `BIGINT` representing cents (e.g., 15000 = $150.00)
- Avoids floating-point precision issues
- Easy to work with for financial calculations

**2. Atomic Transactions**
- Database transactions ensure balance updates are atomic
- Transfer operations update both accounts in a single transaction
- Prevents race conditions and inconsistent balances

**3. UUID-based IDs**
- UUIDs for accounts and transactions prevent enumeration attacks
- No sequential IDs that could leak business information

**4. Simple Error Handling**
- Clear error messages for insufficient funds, invalid accounts, etc.
- Proper HTTP status codes (400 for client errors, 500 for server errors)

### Security Considerations

**Current Security Measures:**
- ✅ SQL injection prevention via parameterized queries
- ✅ Input validation for transaction amounts and account IDs
- ✅ Balance validation prevents overdrafts

**Missing Security Features:**
- ❌ API authentication (no API keys)
- ❌ Rate limiting
- ❌ Request signing/verification
- ❌ Webhook security

## Operational Considerations

### Current Monitoring
- Basic health check endpoint
- Error logging to stdout
- Database connection pooling

### Missing Operational Features
- No structured logging
- No metrics collection
- No distributed tracing
- No graceful shutdown handling

## Data Model Quality

### Strengths
- Clear separation of concerns (accounts vs transactions)
- Atomic operations prevent data inconsistency
- Extensible schema (can add fields without breaking changes)
- Proper foreign key relationships

### Areas for Improvement
- No audit trail (who made changes)
- No soft deletes
- No transaction history compression for high-volume accounts

## Trade-offs Made

### Simplicity vs Features
**Chosen**: Simple, working core functionality
**Trade-off**: Missing advanced features (auth, webhooks, observability)
**Reasoning**: Prioritized getting atomic transaction processing working correctly

### Storage Efficiency vs Precision
**Chosen**: Store amounts as BIGINT cents
**Trade-off**: Slightly less intuitive than decimal types
**Reasoning**: Eliminates floating-point precision issues critical for financial systems

### Performance vs Consistency
**Chosen**: Strong consistency with database transactions
**Trade-off**: Potential performance bottleneck under high load
**Reasoning**: Correctness more important than speed for financial transactions

## Next Steps for Production

1. **Security**: Implement API key authentication system
2. **Webhooks**: Add reliable webhook delivery with retries
3. **Observability**: Add structured logging, metrics, and tracing
4. **Performance**: Add database indexes, connection pooling optimization
5. **Reliability**: Add circuit breakers, timeouts, graceful shutdown
6. **Testing**: Add comprehensive integration and load tests

## Assumptions

- Single currency support (USD) is sufficient for initial version
- Business accounts are identified by simple string business_id
- All transactions are immediately processed (no pending/async processing)
- Webhook delivery can be eventually consistent (not implemented yet)
- API keys would be per-business, not per-account (when implemented)
