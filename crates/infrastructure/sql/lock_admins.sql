-- 消されていない管理者の行を ID の順にロックする。
-- 順を決めないと、互いを消す削除どうしが逆の順でロックを取り合ってデッドロックする
SELECT id
FROM users
WHERE admin
  AND deleted_at IS NULL
ORDER BY id
FOR UPDATE
