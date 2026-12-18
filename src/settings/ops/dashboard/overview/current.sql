SELECT (SELECT count(*) FROM usage)+(SELECT count(*) FROM errors WHERE status_code>=400),
       (SELECT coalesce(sum(tokens),0) FROM usage)
