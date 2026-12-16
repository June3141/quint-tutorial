-- 取り置きの持ち主を、その利用者の削除と直列にする。削除は同じキーを排他で取る (lock_user_for_delete.sql)。
-- 利用者の行を FOR SHARE でロックしないのは、管理者の削除が管理者の行に取るロック (lock_admins.sql) とぶつかり、
-- 管理者の誰かが取り置いている間はどの削除も待つため。
-- 削除済みかは、ロックを取った後の別の文で読む。同じ文で読むと、ロックを待つ前のスナップショットで読む
SELECT true AS "locked!"
FROM (SELECT pg_advisory_xact_lock_shared(hashtext('user:' || $1))) AS lock
