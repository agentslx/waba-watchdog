# Lambda Function URLs (IAM auth) behind a Cloudflare Worker proxy

Lambdas are exposed only as Function URLs with `AWS_IAM` auth; a small TypeScript Cloudflare Worker on `api.<domain>` routes requests and signs them with SigV4 (an IAM user allowed only `lambda:InvokeFunctionUrl`). This keeps Lambda URLs private from the frontend and free forever. API Gateway HTTP API is free only for 12 months; CloudFront + OAC was rejected because OAC needs the client to send a payload hash on POST, which Meta's webhooks don't.
