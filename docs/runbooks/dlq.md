# Dead-letter queues (DLQ)

Domains that get async events (SNS subscriptions, EventBridge Scheduler) have one SQS DLQ: `saas-template-<stack>-<domain>-dlq` (today: `billing`). An event lands there after the Lambda failed it 3 times (1 try + 2 retries). Messages are kept 14 days, then deleted. A message there is a lost fact until someone redrives it, for example `workspace.created` (no trial started) or a failed `end-expired-trials` run.

## Alarm

Pulumi creates one CloudWatch alarm per DLQ, `saas-template-<stack>-<domain>-dlq-not-empty` (`ApproximateNumberOfMessagesVisible > 0`, 5 min), to the SNS topic `saas-template-<stack>-alarms` with an email subscription to `alarmEmail` (default `budgetEmail`). Confirm the subscription email once after the first deploy. Without either config key there are no alarms (the deploy prints a warning). Cost: 10 standard alarms are free per account; one per DLQ per stack stays far below.

## What to do

1. Look at the messages (they are not deleted by reading; set the visibility timeout low):

   ```sh
   URL=$(cd deployment && pulumi stack output dlqUrls -s <stack> --json | jq -r .billing)
   aws sqs receive-message --queue-url "$URL" --max-number-of-messages 10 --visibility-timeout 5 \
     --attribute-names All --message-attribute-names All
   ```

   SNS messages carry the event (`event_type`, id, body). Scheduler and Lambda async messages carry the original input plus error attributes (`ERROR_CODE`, `ERROR_MESSAGE`).

2. Find the cause in the logs: `aws logs tail /aws/lambda/saas-template-<stack>-<domain> --since 1d`, and Sentry. Fix and deploy first, else a redrive fails again.

3. Redrive. Handlers are idempotent (they dedupe by event id), so a second delivery is safe.
   - SNS events (SQS "start DLQ redrive" cannot send back to SNS): re-invoke the Lambda with the message body (`aws lambda invoke --function-name saas-template-<stack>-<domain> --invocation-type Event --payload file://msg.json /dev/null`, where `msg.json` is the SNS record as in `infra_runtime::testing::sns_event`), then delete the message (`aws sqs delete-message --queue-url "$URL" --receipt-handle <handle>`).
   - Scheduled jobs: nothing to replay; the next run does the work (jobs read state, not the event). Delete the message once a run succeeded.

4. The alarm goes back to OK when the queue is empty.
