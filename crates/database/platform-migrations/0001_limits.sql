-- Hosting defaults apply to every account, even before its first project.
CREATE SCHEMA platform;
CREATE TABLE platform.defaults (
    singleton boolean PRIMARY KEY CHECK (singleton),
    repository_limit integer NOT NULL CHECK (repository_limit >= 0)
);

INSERT INTO platform.defaults (singleton, repository_limit) VALUES (true, 3);
