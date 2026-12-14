-- Only the adapter-owned content slot can hold a tagged array. Public v1
-- descriptors remain traversable by runtime_run_merkle_roots; the stored
-- edge relation, not a scan of canonical sidecars, supplies the closure.
create or replace function runtime_original_json(projection jsonb, originals jsonb, field_name text)
returns json language plpgsql stable as $$
declare slot jsonb; tree jsonb; owner_scope uuid; owner_app uuid; indirect boolean;
begin
    if originals is null or not (originals ? field_name) then return projection::json; end if;
    slot := originals->field_name;
    if slot='null'::jsonb then return null; end if;
    if jsonb_typeof(slot)='string' then return (originals->>field_name)::json; end if;
    if slot->'v'='1'::jsonb then
        owner_scope := (slot->>'scope_id')::uuid; owner_app := (slot->>'application_id')::uuid;
        tree := slot->'tree';
        indirect := field_name='content' and originals->'_merkle_descriptor_page'='true'::jsonb;
    elsif field_name='content' and jsonb_typeof(slot)='array' and slot->>0 in ('m2','p2') then
        if jsonb_array_length(slot)<>4 or jsonb_typeof(slot->3)<>'string'
           or jsonb_typeof(slot->1)<>'string' or jsonb_typeof(slot->2)<>'string' then
            raise exception 'invalid compact Merkle descriptor';
        end if;
        owner_scope := (slot->>1)::uuid; owner_app := (slot->>2)::uuid;
        tree := (slot->>3)::jsonb;
        indirect := slot->>0='p2';
    else
        raise exception 'unsupported runtime JSON sidecar for %',field_name;
    end if;
    if indirect then
        tree := runtime_merkle_json(tree,owner_scope,owner_app)::jsonb;
    end if;
    return runtime_merkle_json(tree,owner_scope,owner_app);
end $$;

create or replace function runtime_search_projection(projection jsonb, originals jsonb, field text)
returns jsonb language sql stable as $$
    select case when originals->field->'v'='1' or
        (field='content' and jsonb_typeof(originals->field)='array' and originals->field->>0 in ('m2','p2')) then
        regexp_replace(runtime_original_json(projection,originals,field)::text,
            $re$(?<!\\)((?:\\\\)*)\\u0000$re$,$to$\1\\\\u0000$to$,'g')::jsonb
        else projection end
$$;

-- A deterministic one-way transition, not a session setting or a trigger
-- bypass. Only accept the exact adapter envelope, including tenant and flag.
create function runtime_compact_merkle_v1(c runtime_canonical_contents)
returns jsonb language plpgsql immutable strict as $$
declare
    tree jsonb := c.raw_json_payloads#>'{content,tree}';
    indirect boolean := c.raw_json_payloads ? '_merkle_descriptor_page';
    expected jsonb;
    packed jsonb;
begin
    if c.content <> 'null'::jsonb or jsonb_typeof(tree) is distinct from 'object' then return null; end if;
    expected := jsonb_build_object('content',jsonb_build_object('v',1,'scope_id',c.scope_id,
        'application_id',c.application_id,'tree',tree));
    if indirect then expected := expected || '{"_merkle_descriptor_page":true}'::jsonb; end if;
    if expected::text <> c.raw_json_payloads::text then return null; end if;
    packed := jsonb_build_object('content',jsonb_build_array(case when indirect then 'p2' else 'm2' end,
        c.scope_id,c.application_id,tree::text));
    if pg_column_size(packed) >= pg_column_size(c.raw_json_payloads)
       or octet_length(packed::text) >= 4096
       or ((packed#>>'{content,3}')::jsonb)::text <> tree::text then return null; end if;
    return packed;
end $$;

create or replace function reject_runtime_canonical_content_update()
returns trigger language plpgsql as $$
declare expected runtime_canonical_contents;
begin
    expected := old;
    expected.raw_json_payloads := runtime_compact_merkle_v1(expected);
    if expected.raw_json_payloads is not null and new is not distinct from expected then
        return expected;
    end if;
    raise exception 'runtime canonical content is immutable';
end $$;

-- Opt-in, one row per call. No migration-time table walk. Verify even the
-- ordered JSON rendering across the transition; an error rolls it back.
create function runtime_recode_merkle_metadata(candidate uuid, owner_scope uuid, owner_app uuid)
returns boolean language plpgsql as $$
declare c runtime_canonical_contents; packed jsonb; before_json text; after_json text;
begin
    select * into c from runtime_canonical_contents
        where id=candidate and scope_id=owner_scope and application_id=owner_app for update;
    if not found then return false; end if;
    packed := runtime_compact_merkle_v1(c);
    if packed is null then return false; end if;
    before_json := runtime_original_json(c.content,c.raw_json_payloads,'content')::text;
    update runtime_canonical_contents set raw_json_payloads=packed where id=candidate
        returning runtime_original_json(content,raw_json_payloads,'content')::text into strict after_json;
    if before_json is distinct from after_json then raise exception 'Merkle recode mismatch'; end if;
    return true;
end $$;

-- Comparison only: undo the exact compact envelope, never rewrite a target.
-- Size/TOAST eligibility governs physical recoding, not archive identity. Both
-- writers read tree_text as jsonb; reject duplicate keys before that cast and
-- compare the resulting text (including numeric scale and ordered pair arrays).
create function runtime_restore_merkle_identity(c jsonb)
returns text language plpgsql immutable strict as $$
declare
    raw jsonb := c->'raw_json_payloads';
    slot jsonb := raw->'content';
    tag text := slot->>0;
    tree_text text := slot->>3;
    legacy jsonb;
begin
    if c->'content' is distinct from 'null'::jsonb then return null; end if;
    if jsonb_typeof(slot) = 'object' then
        -- A v1 row can only match the exact envelope reconstructed below.
        return c::text;
    end if;
    if tag is null or tag not in ('m2','p2') or tree_text is null
       or raw is distinct from jsonb_build_object('content',jsonb_build_array(
            tag,c->'scope_id',c->'application_id',tree_text))
       or tree_text is not json object with unique keys then return null; end if;
    legacy := jsonb_build_object('content',jsonb_build_object('v',1,
        'scope_id',c->'scope_id','application_id',c->'application_id','tree',tree_text::jsonb));
    if tag='p2' then legacy := legacy || '{"_merkle_descriptor_page":true}'::jsonb; end if;
    return jsonb_set(c,'{raw_json_payloads}',legacy)::text;
exception when data_exception then
    -- JSON may be valid but not representable as jsonb (e.g. escaped NUL).
    return null;
end $$;
