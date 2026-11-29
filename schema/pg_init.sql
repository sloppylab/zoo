-- Once per database (schema public): extensions and SQLite-compat functions used by the legacy Python SQL.
CREATE EXTENSION IF NOT EXISTS vector;
CREATE EXTENSION IF NOT EXISTS pg_trgm;
-- round(double precision, int): SQLite allows it, Postgres only has round(numeric, int)
CREATE OR REPLACE FUNCTION public.round(double precision, integer) RETURNS double precision LANGUAGE sql IMMUTABLE STRICT AS 'select round($1::numeric, $2)::double precision';
-- sum(boolean): SQLite counts true values
CREATE OR REPLACE FUNCTION public.bool_to_int(bigint, boolean) RETURNS bigint LANGUAGE sql IMMUTABLE AS 'select coalesce($1,0) + coalesce($2::int,0)';
DO $$ BEGIN CREATE AGGREGATE public.sum(boolean) (sfunc = public.bool_to_int, stype = bigint);
EXCEPTION WHEN duplicate_function THEN NULL; END $$;
-- scalar max/min of two values (SQLite): NULL if any is NULL
CREATE OR REPLACE FUNCTION public.max(a anycompatible, b anycompatible) RETURNS anycompatible LANGUAGE sql IMMUTABLE AS 'select case when a is null or b is null then null else greatest(a, b) end';
CREATE OR REPLACE FUNCTION public.min(a anycompatible, b anycompatible) RETURNS anycompatible LANGUAGE sql IMMUTABLE AS 'select case when a is null or b is null then null else least(a, b) end';
