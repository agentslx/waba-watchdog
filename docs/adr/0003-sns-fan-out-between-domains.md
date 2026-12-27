# SNS fan-out between domain Lambdas

Domains talk through an SNS topic with filter policies pushing to Lambda subscriptions (behind the `event-bus` module), not SQS queues. Lambda's SQS poller makes ~600k+ requests per idle queue per month, so 3–4 queues would break the 1M free SQS requests and the $0 rule; SNS push has no idle cost and gives async retry + DLQ.

## Considered Options

- DynamoDB Streams: free, but AWS advises ≤2 consumers per stream.

## Delivery

At-least-once. Publishers publish first and write their dedupe markers only after the publish succeeded (a crash in between means a re-publish, never a lost event). Every envelope carries a stable event id (`Envelope::with_id`, derived from the fact, not random); consumers are idempotent and dedupe by event id. SNS itself may also redeliver.
