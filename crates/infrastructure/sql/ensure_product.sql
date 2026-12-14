INSERT INTO products (id, stock)
VALUES ($1, 0)
ON CONFLICT (id) DO NOTHING
