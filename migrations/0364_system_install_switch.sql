-- A prepared directory holds hard links to both images until the cutover is durable.
CREATE TABLE system_install_switch (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    stage TEXT NOT NULL,
    executable TEXT NOT NULL,
    local_rollback INTEGER NOT NULL CHECK(local_rollback IN (0,1))
) STRICT;
