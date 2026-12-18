# Call a gRPC method

Press `Ctrl+Shift+P` and choose `gRPC client`. Enter the server origin, including the scheme and port. Use `https` for TLS with system trust or `http` for a plaintext HTTP/2 development server such as `http://127.0.0.1:50051`. No workspace cookies, headers or authentication are attached.

Choose `Open .proto` and select the service and its imports together. Imports resolve by file name and include well-known Google types. The client reads only the selected files (up to 64 files and 4 MiB total). Alternatively, `Reflection` asks the server for its v1 service descriptions. Reload reflection after changing servers.

Pick a method and enter protobuf JSON. For example, call `grpc.health.v1.Health/Check` with `{}` to check the whole server.

## Interactive streams

Choose `Start stream`. A server stream sends the current request once and displays each response immediately. For a client or bidirectional stream, enter a single message and press `Send` or `Ctrl+Enter` for each message. An invalid message leaves the stream open. If the four-message queue fills, wait and retry.

Choose `Finish sending` to close the outgoing side and keep listening for replies. `Cancel` stops both directions. The message list follows the latest event. Click an event to inspect it and choose `Follow latest` to resume. Outgoing entries record queuing, not delivery.

Enter text metadata as a JSON object such as `{"x-team":"qa"}`. Use lowercase keys. Reserved transport headers and binary values are rejected. Only method calls use this metadata. Inspect response headers and trailers after a successful call. Common credential fields are hidden. Review custom values before sharing a response.

Set an optional deadline of 1 to 3600 seconds. A batch call also respects the application timeout. With a blank deadline live streams stay open until cancellation, completion or a connection error. Each input is limited to 1 MiB and each response to 4 MiB. The view retains the latest 128 events within a 4 MiB JSON budget. Older entries expire. Closing the dialog cancels the call and clears its state.

## Saved calls

Enter a name and choose `Save call` to store the address, schema, method, request JSON, deadline and metadata together in protected local storage. Saving the same name replaces that entry. Each workspace and environment has its own set of up to 64 calls within 16 MiB. Enter a name and choose `Open saved` to restore without contacting the server. With an empty name the button lists saved names. Responses and stream history are excluded.

The schema picker accepts selected .proto files or one compiled FileDescriptorSet (.binpb, .protoset or .fds), including local exports from Buf. A restored call uses its saved descriptor snapshot. Reload the schema to update it.

## Batch calls

`Invoke` uses the application request timeout. Use a JSON array for a finite client stream. Server streams return a JSON array at completion. The limits are 128 messages each way, 1 MiB total input and 4 MiB total output.

## Run calls in Runner

Configure a method or open a saved call, then choose Open in Runner. The client verifies the address, schema, message types, metadata and deadline before queueing anything. Runner starts with the gRPC step selected. You can also select HTTP steps, reorder them and repeat the plan. Each iteration starts a new call. Confirm the destination before starting or retrying.

| RPC | Input in the gRPC client | Result for step checks |
| --- | --- | --- |
| Unary | One JSON message | One reply |
| Server stream | One JSON message | Array of replies in arrival order |
| Client stream | JSON array of messages | One reply after closing the outgoing stream |
| Bidirectional | JSON array of messages | Array of replies in arrival order |

For example, enter `[{"value":12},{"value":30}]` for a client stream that sums two numbers. Set JSON pointer to `/value` and Equals to `42`. Use Message interval to pause up to 60 seconds between messages. A bidirectional call can also wait for one reply per input. Enable this only when the server responds to each message without waiting for the client to finish. In this mode the interval starts after the preceding reply.

For a long-lived server stream such as `grpc.health.v1.Health/Watch`, enter `1` under First replies. Check `/0/status` in the resulting array. A sample ends the call after the requested number of replies and fails if the stream closes too soon. The report marks it Sample and leaves status empty because the final gRPC status is unknown. A blank field waits for completion and checks the final status.

JSON reports include message counts, time to the first reply and the sample flag for completed stream steps. The outgoing count measures messages handed to the transport. Status 0 indicates normal gRPC completion. A JSON or time check can still fail that step. Common HTTP checks apply to HTTP steps only.

Each call accepts up to 128 messages each way, 1 MiB total input and 4 MiB total JSON output. The earlier of the call deadline and Runner timeout takes effect. Stopping a run cancels active calls. Pause holds new steps while in-flight streams continue. Use the interactive gRPC client to send individual messages manually.

gRPC steps are temporary. Save the original call in the gRPC client to reopen it. Runner supports JSON pointers, schema, numeric ranges and elapsed time on these steps. Datasets, variable outputs, actions and scenario export require HTTP steps.
