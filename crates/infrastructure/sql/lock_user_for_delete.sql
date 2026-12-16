-- 削除する利用者の取り置きと直列にする。キーは lock_owner.sql と同じにすること
SELECT true AS "locked!"
FROM (SELECT pg_advisory_xact_lock(hashtext('user:' || $1))) AS lock
