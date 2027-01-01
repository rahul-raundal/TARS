-- Safe to run again. A newer script replaces the functions and keeps the data.
create or replace function public.tars_script()
returns integer language sql immutable set search_path = '' as $$ select 1 $$;

create table if not exists public.tars_space (
  only_one boolean primary key default true check (only_one),
  space_id uuid   not null,
  format   integer not null,
  seq      bigint not null default 0,
  key_box  jsonb  not null
);

create table if not exists public.tars_objects (
  name text   primary key,
  seq  bigint not null unique,
  data bytea  not null
);

-- The last push of each computer, in case it never heard the answer.
create table if not exists public.tars_devices (
  device uuid   primary key,
  change uuid   not null,
  seq    bigint not null
);

alter table public.tars_space   enable row level security;
alter table public.tars_objects enable row level security;
alter table public.tars_devices enable row level security;

-- Everything after p_after, oldest first, about 4 MB at a time.
create or replace function public.tars_pull(p_space uuid, p_device uuid, p_after bigint)
returns jsonb language sql stable set search_path = '' as $$
  select jsonb_build_object(
    'head', s.seq,
    'format', s.format,
    'last_push', (select jsonb_build_object('change', d.change, 'seq', d.seq)
                  from public.tars_devices d where d.device = p_device),
    'items', coalesce((
      select jsonb_agg(jsonb_build_object(
               'name', part.name, 'seq', part.seq,
               'data', translate(encode(part.data, 'base64'), E'\n', ''))
               order by part.seq)
      from (
        select o.*, sum(octet_length(o.data)) over (order by o.seq)
                      - octet_length(o.data) as before
        from (select * from public.tars_objects
              where seq > p_after order by seq limit 500) o
      ) part
      where part.before < 4000000
    ), '[]'::jsonb))
  from public.tars_space s where s.space_id = p_space;
$$;

-- Single objects by name, for bringing back something deleted here.
create or replace function public.tars_get(p_space uuid, p_names text[])
returns jsonb language sql stable set search_path = '' as $$
  select coalesce(jsonb_agg(jsonb_build_object(
           'name', o.name, 'seq', o.seq,
           'data', translate(encode(o.data, 'base64'), E'\n', ''))), '[]'::jsonb)
  from public.tars_objects o
  where o.name = any (p_names)
    and exists (select 1 from public.tars_space s where s.space_id = p_space);
$$;

-- Saves all items or none, and only for a sender that has seen everything.
create or replace function public.tars_push(
  p_space uuid, p_device uuid, p_format integer, p_base bigint, p_change uuid,
  p_items jsonb)
returns jsonb language plpgsql set search_path = '' as $$
declare
  v_space public.tars_space;
  v_seq   bigint;
  v_item  jsonb;
begin
  -- The lock makes senders wait for each other, so numbers become visible in order.
  select * into v_space from public.tars_space where space_id = p_space for update;
  if not found then
    return jsonb_build_object('result', 'other_space');
  elsif v_space.format <> p_format then
    return jsonb_build_object('result', 'other_format', 'format', v_space.format);
  elsif v_space.seq <> p_base then
    return jsonb_build_object('result', 'behind', 'head', v_space.seq);
  end if;
  v_seq := v_space.seq;
  for v_item in select value from jsonb_array_elements(p_items) loop
    v_seq := v_seq + 1;
    insert into public.tars_objects (name, seq, data)
    values (v_item ->> 'name', v_seq, decode(v_item ->> 'data', 'base64'))
    on conflict (name) do update set seq = excluded.seq, data = excluded.data;
  end loop;
  update public.tars_space set seq = v_seq where space_id = p_space;
  insert into public.tars_devices (device, change, seq)
  values (p_device, p_change, v_seq)
  on conflict (device) do update set change = excluded.change, seq = excluded.seq;
  return jsonb_build_object('result', 'saved', 'head', v_seq);
end;
$$;

revoke all on public.tars_space, public.tars_objects, public.tars_devices
  from public, anon, authenticated;
grant select, insert, update, delete
  on public.tars_space, public.tars_objects, public.tars_devices to service_role;
revoke execute on function
  public.tars_script(),
  public.tars_pull(uuid, uuid, bigint),
  public.tars_get(uuid, text[]),
  public.tars_push(uuid, uuid, integer, bigint, uuid, jsonb)
  from public, anon, authenticated;
grant execute on function
  public.tars_script(),
  public.tars_pull(uuid, uuid, bigint),
  public.tars_get(uuid, text[]),
  public.tars_push(uuid, uuid, integer, bigint, uuid, jsonb)
  to service_role;

notify pgrst, 'reload schema';
