-- The selected task is an inclusive upper bound, even when it is a control
-- event. Only stable task IDs participate in pagination, never provider items.
with anchor as (
    select coalesce((select log_task_run_id from application_run_log_summaries
                     where application_id=$1 and flow_run_id=$3),$3::uuid) id
), owner as (
    select c.* from application_conversations c
    where c.application_id=$1 and c.id=case when $2 ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' then $2::uuid end
), grouped as materialized (
    -- Older external conversation callers still use their opaque external key.
    select r.id, min(m.sequence) as pos, false as task,
           coalesce(r.log_context->>'request_kind','') not in ('prewarm','compaction') as business
    from application_conversation_messages m
    join application_conversations c on c.id=m.conversation_id and c.application_id=$1
    join flow_runs r on r.id=m.flow_run_id and r.application_id=$1
    where m.application_id=$1 and c.external_conversation_id=$2 and not exists(select 1 from owner)
      and (($3::uuid is null and not exists (select 1 from application_conversations other
          where other.application_id=$1 and other.external_conversation_id=$2 and other.id<>c.id))
          or exists (select 1 from application_conversation_messages am
          join anchor on anchor.id=am.flow_run_id where am.conversation_id=c.id and am.application_id=$1))
      and (r.import_job_id is null or exists(select 1 from run_archive_import_jobs j where j.id=r.import_job_id and j.status='succeeded'))
    group by r.id
    union all
    select t.id,(extract(epoch from t.started_at)*1000000)::bigint,true,
           t.call_kind not in ('compact','count_tokens') and coalesce(r.log_context->>'request_kind','') not in ('prewarm','compaction')
    from application_run_log_tasks t join flow_runs r on r.id=t.id
    join owner c on c.application_id=t.application_id and c.api_key_id is not distinct from t.api_key_id
        and coalesce(c.external_user,'')=coalesce(t.external_user,'')
    where t.application_id=$1 and t.is_root and t.source_kind='native'
      and (t.log_conversation_id=c.id or (
        t.compatibility_mode in ('anthropic-messages-v1','openai-chat-completions-v1')
        and t.external_conversation_id is not null
        and ((c.client_thread_id is null and t.log_conversation_id is null and c.external_conversation_id=t.external_conversation_id)
          or (t.log_conversation_id is null and c.client_protocol=t.compatibility_mode and c.client_thread_id=t.external_conversation_id))
        and exists(select 1 from application_conversation_messages m
                   join application_conversations old on old.id=m.conversation_id
                   where m.application_id=$1 and m.flow_run_id=t.id and old.application_id=$1
                     and old.api_key_id is not distinct from c.api_key_id
                     and old.external_user is not distinct from c.external_user
                     and old.external_conversation_id=t.external_conversation_id)
        and exists(select 1 from application_run_log_tasks a join anchor on a.id=anchor.id
                   where a.application_id=$1 and a.compatibility_mode=t.compatibility_mode
                   and a.external_conversation_id=t.external_conversation_id)))
), ordered as (
    select g.*,row_number() over(order by pos,id) rn,count(*) over() total
    from grouped g where business and exists(select 1 from applications where id=$1 and lifecycle_state='active')
      and ($3::uuid is null or (pos,id) <= (select a.pos,a.id from grouped a join anchor on anchor.id=a.id))
), windowed as (
    select * from ordered where ($4::uuid is null or rn < (select rn from ordered where id=$4))
      and ($5::uuid is null or rn > (select rn from ordered where id=$5))
    order by case when $5::uuid is null then -rn else rn end limit $6
)
select (select id from ordered where rn=1) as opening_id,
       w.id,coalesce(t.status,r.status) status,coalesce(t.started_at,r.started_at) started_at,case when w.task then t.finished_at else r.finished_at end finished_at,
       case when w.task then coalesce(src.input_text,t.user_input) else legacy.query end as query,
       src.input_original query_original,src.input_raw_source query_raw_source,
       src.input_raw_path query_raw_path,src.input_raw_mode query_raw_mode,
       coalesce((select m.model from application_run_conversation_message_items m
                 where m.flow_run_id=coalesce(t.final_output_run_id,t.id) and m.model is not null
                 order by m.is_current desc,m.display_sequence desc limit 1),t.requested_model_id) model,
       case when not w.task then legacy.answer when t.outcome='final_answer_observed' then t.final_output end as answer,
       min(w.rn) over()>1 has_before, max(w.rn) over()<w.total has_after
from windowed w join flow_runs r on r.id=w.id
left join application_run_log_tasks t on w.task and t.id=w.id
left join lateral application_run_log_task_user_input_source(t.id) src on true
left join lateral (
    select (array_agg(m.content order by m.sequence) filter(where m.role='user'))[1] query,
           (array_agg(m.content order by m.sequence desc) filter(where m.role='assistant'))[1] answer
    from application_conversation_messages m join application_conversations c on c.id=m.conversation_id
    where not w.task and m.flow_run_id=w.id and m.application_id=$1 and c.external_conversation_id=$2
) legacy on true order by w.rn
