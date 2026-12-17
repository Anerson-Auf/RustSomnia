# Call a gRPC method

Press `Ctrl+Shift+P` and choose `gRPC client`. Enter the server origin, including the scheme and port. Use `https` for TLS with system trust or `http` for a plaintext HTTP/2 development server such as `http://127.0.0.1:50051`. No workspace cookies, headers or authentication are attached.

Choose `Open .proto` and select the service and its imports together. Imports resolve by file name and include well-known Google types. The client reads only the selected files (up to 64 files and 4 MiB total). Alternatively, `Reflection` asks the server for its v1 service descriptions. Reload reflection after changing servers.

Pick a method and enter protobuf JSON. For example, call `grpc.health.v1.Health/Check` with `{}` to check the whole server.

## Interactive streams

Choose `Start stream`. A server stream sends the current request once and displays each response immediately. For a client or bidirectional stream, enter a single message and press `Send` or `Ctrl+Enter` for each message. An invalid message leaves the stream open. If the four-message queue fills, wait and retry.

Choose `Finish sending` to close the outgoing side and keep listening for replies. `Cancel` stops both directions. The message list follows the latest event. Click an event to inspect it and choose `Follow latest` to resume. Outgoing entries record queuing, not delivery.

Live streams stay open until cancellation, completion or a connection error. Each input is limited to 1 MiB and each response to 4 MiB. The view retains the latest 128 events within a 4 MiB JSON budget. Older entries expire. Closing the dialog cancels the call and clears its state.

## Batch calls

`Invoke` uses the application request timeout. Use a JSON array for a finite client stream. Server streams return a JSON array at completion. The limits are 128 messages each way, 1 MiB total input and 4 MiB total output.
