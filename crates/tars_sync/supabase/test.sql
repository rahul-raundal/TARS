-- What setup.sql promises. test.sh runs it as the role that a secret key gets.
\set ON_ERROR_STOP on
set role service_role;

create temp table ids as select
  '00000000-0000-0000-0000-000000000001'::uuid as space,
  '00000000-0000-0000-0000-00000000000a'::uuid as a,
  '00000000-0000-0000-0000-00000000000b'::uuid as b;

insert into public.tars_space (space_id, format, key_box) select space, 1, '{}' from ids;

do $$
declare
  i      ids;
  r      jsonb;
  v_last bigint;
  v_got  integer;
  v_all  integer := 0;
  v_pages integer := 0;
  v_change uuid := gen_random_uuid();
  one    jsonb := '[{"name":"x","data":"AQID"}]';
begin
  select * into i from ids;
  assert public.tars_script() = 1, 'number of the script';

  r := public.tars_push(i.space, i.a, 1, 0, v_change, one);
  assert r = '{"result":"saved","head":1}', 'first push: ' || r;

  -- An answer that was lost: the next pull names the push.
  r := public.tars_pull(i.space, i.a, 0);
  assert (r #>> '{last_push,change}')::uuid = v_change, 'the last push is remembered';
  assert r #>> '{items,0,data}' = 'AQID', 'bytes come back as they were';
  assert public.tars_pull(i.space, i.b, 0) -> 'last_push' = 'null', 'another computer has no last push';

  r := public.tars_push(i.space, i.b, 1, 0, gen_random_uuid(), one);
  assert r = '{"result":"behind","head":1}', 'a late sender is refused: ' || r;
  r := public.tars_push(i.space, i.b, 2, 1, gen_random_uuid(), one);
  assert r ->> 'result' = 'other_format', 'other format: ' || r;
  r := public.tars_push(gen_random_uuid(), i.b, 1, 1, gen_random_uuid(), one);
  assert r ->> 'result' = 'other_space', 'other space: ' || r;
  assert public.tars_pull(gen_random_uuid(), i.a, 0) is null, 'pull of another space';
  assert public.tars_get(gen_random_uuid(), array['x']) = '[]', 'get of another space';
  assert jsonb_array_length(public.tars_get(i.space, array['x', 'missing'])) = 1, 'get by name';

  -- A push with one bad item saves nothing.
  begin
    perform public.tars_push(i.space, i.a, 1, 1, gen_random_uuid(),
      '[{"name":"y","data":"AQID"},{"name":"z","data":"?"}]');
    assert false, 'bad data was accepted';
  exception when invalid_parameter_value then null;
  end;
  r := public.tars_pull(i.space, i.a, 1);
  assert r ->> 'head' = '1' and r -> 'items' = '[]', 'all or nothing: ' || r;

  -- A second version replaces the first and moves to the end.
  r := public.tars_push(i.space, i.a, 1, 1, gen_random_uuid(), '[{"name":"x","data":"BA=="}]');
  r := public.tars_pull(i.space, i.a, 1);
  assert jsonb_array_length(r -> 'items') = 1 and r #>> '{items,0,data}' = 'BA==', 'replaced: ' || r;

  -- 1,200 small objects, one of 5 MB, and three of 1.5 MB.
  r := public.tars_push(i.space, i.a, 1, 2, gen_random_uuid(),
    (select jsonb_agg(jsonb_build_object('name', 'small' || n, 'data', 'AQID')) from generate_series(1, 1200) n));
  r := public.tars_push(i.space, i.a, 1, 1202, gen_random_uuid(), jsonb_build_array(
    jsonb_build_object('name', 'huge', 'data', encode(convert_to(repeat('a', 5000000), 'UTF8'), 'base64'))));
  r := public.tars_push(i.space, i.a, 1, 1203, gen_random_uuid(),
    (select jsonb_agg(jsonb_build_object('name', 'large' || n,
       'data', encode(convert_to(repeat('b', 1500000), 'UTF8'), 'base64'))) from generate_series(1, 3) n));
  assert r ->> 'head' = '1206', 'large push: ' || r;

  v_last := 0;
  loop
    r := public.tars_pull(i.space, i.b, v_last);
    v_got := jsonb_array_length(r -> 'items');
    exit when v_got = 0;
    assert v_got <= 500, 'a page is too long';
    assert (r #>> '{items,0,seq}')::bigint > v_last, 'pages go forward';
    assert position(E'\n' in r #>> '{items,0,data}') = 0, 'base64 in one line';
    v_last := (r #>> array['items', (v_got - 1)::text, 'seq'])::bigint;
    v_all := v_all + v_got;
    v_pages := v_pages + 1;
  end loop;
  assert v_all = 1205 and v_last = 1206, format('pages lost something: %s up to %s', v_all, v_last);
  raise notice 'read % objects in % pages', v_all, v_pages;
end;
$$;

-- The public key must reach nothing.
do $$
declare
  v_role text;
  v_call text;
  v_calls text[] := array[
    'select * from public.tars_space', 'select * from public.tars_objects',
    'select * from public.tars_devices', 'delete from public.tars_objects',
    'select public.tars_script()',
    'select public.tars_pull(gen_random_uuid(), gen_random_uuid(), 0)',
    'select public.tars_get(gen_random_uuid(), array[''x''])',
    'select public.tars_push(gen_random_uuid(), gen_random_uuid(), 1, 0, gen_random_uuid(), ''[]'')'];
begin
  reset role;
  foreach v_role in array array['anon', 'authenticated'] loop
    foreach v_call in array v_calls loop
      begin
        execute format('set local role %I', v_role);
        execute v_call;
        raise exception '% may run: %', v_role, v_call;
      exception when insufficient_privilege then null;
      end;
      reset role;
    end loop;
  end loop;
end;
$$;
\echo setup.sql does what it should
