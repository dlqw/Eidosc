# Run a local notes service

The example stores one text value per key in a JSON file. It listens on the IPv4 loopback interface and uses two local packages. [Line server](../../packages/line-server/README.md) reads one request per connection. [Store](../../packages/store/README.md) publishes a new snapshot when a change succeeds.

From the repository root, run the following command with a matching Eidos 1.7.0 SDK.

```sh
eidosc run examples/notes --locked --offline --standalone -- notes.json 4717
```

Open another terminal. Each command below opens a separate connection.

```sh
printf 'put work draft\n' | nc 127.0.0.1 4717
printf 'move work archive\n' | nc 127.0.0.1 4717
printf 'get archive\n' | nc 127.0.0.1 4717
printf 'delete archive\n' | nc 127.0.0.1 4717
```

The replies are `saved`, `moved`, `draft` and `deleted`. A move to an existing destination leaves both values unchanged. An unknown key returns `missing`. Keys and values are single words. Use a separate database path for each application.

The arguments are the database path, port, request count and maximum lifetime in milliseconds. Port `0` asks the system to choose a port. The process prints the bound port. Count `-1` and lifetime `0` disable the respective limits. An idle listener or a timed-out read does not consume a request. The example processes connections one at a time. Each line is limited to 8,192 bytes before the newline and has a one-second read budget. The service has no authentication or transport encryption. Keep it on a trusted local machine.
