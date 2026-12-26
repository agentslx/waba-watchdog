# SNS fan-out between domain Lambdas

Domains talk through an SNS topic with filter policies pushing to Lambda subscriptions (behind the `event-bus` module), not SQS queues. Lambda's SQS poller makes ~600k+ requests per idle queue per month, so 3–4 queues would break the 1M free SQS requests and the $0 rule; SNS push has no idle cost and gives async retry + DLQ.

## Considered Options

- DynamoDB Streams: free, but AWS advises ≤2 consumers per stream.
