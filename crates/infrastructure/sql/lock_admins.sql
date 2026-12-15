-- 消されていない管理者の行を ID の順にロックする。
-- 順を決めないと、互いを消す削除どうしが逆の順でロックを取り合ってデッドロックする。
-- FOR UPDATE にすると、取り置きの外部キーの確認 (FOR KEY SHARE) とぶつかり、
-- 管理者の誰かが取り置きを作っている間はどの削除も待つ。削除どうしは NO KEY UPDATE で足りる
SELECT id
FROM users
WHERE admin
  AND deleted_at IS NULL
ORDER BY id
FOR NO KEY UPDATE
