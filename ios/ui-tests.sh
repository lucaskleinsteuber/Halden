#!/bin/bash
# The app's UI tests in the simulator, against a real Halden server started here for the time of
# the tests (the simulator reaches the Mac on 127.0.0.1). Extra arguments go to xcodebuild, e.g.
#   ios/ui-tests.sh -only-testing:HaldenUITests/HaldenUITests/testSigningInWithAPasswordAgainstTheRealServer
set -euo pipefail
cd "$(dirname "$0")"
./fetch-onnxruntime.sh
server=${HALDEN_SERVER:-$PWD/../server/target/debug/halden}
[ -x "$server" ] || { echo "Build the server first: cd server && cargo build" >&2; exit 1; }
work=$(mktemp -d)
password="ui tests password $RANDOM$RANDOM"
port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
config=(--config "$work/config.toml")
"$server" "${config[@]}" setup --name ui-tests --data-dir "$work/data" --library-dir "$work/library" > /dev/null
"$server" "${config[@]}" config set server.bind 127.0.0.1 > /dev/null
"$server" "${config[@]}" config set server.port "$port" > /dev/null
"$server" "${config[@]}" config set network.bonjour false > /dev/null
printf '%s\n' "$password" | "$server" "${config[@]}" user add lucas --owner > /dev/null
# The server never asks the real GitHub for updates here, and searches with stand-in models
# (only debug builds listen to these).
# In the CI every request is logged, and shown when a test failed (the log goes with the run).
log=info
[ -n "${CI:-}" ] && log=info,tower_http=debug
HALDEN_UPDATE_API=http://127.0.0.1:9/no-releases HALDEN_FAKE_MODELS=1 RUST_LOG=$log \
  "$server" "${config[@]}" serve > "$work/server.log" 2>&1 &
pid=$!
finish() {
  local status=$?
  set +e
  kill $pid 2> /dev/null
  wait $pid 2> /dev/null
  if [ $status -ne 0 ] && [ -n "${CI:-}" ]; then
    echo "::group::Server requests (newest last)"
    grep -oE 'method=[A-Z]+ uri=[^ ]+|status=[0-9]+|WARN.*|ERROR.*' "$work/server.log" \
      | sed -E 's#https://127\.0\.0\.1:[0-9]+##; s#[0-9a-f]{8}-[0-9a-f-]{27}#ID#g' | uniq -c | tail -n 400
    echo "::endgroup::"
  fi
  rm -rf "$work"
  exit $status
}
trap finish EXIT
for _ in $(seq 1 100); do
  "$server" "${config[@]}" health > /dev/null 2>&1 && break
  sleep 0.1
done
device=${SIMULATOR:-$(xcrun simctl list devices available -j \
  | jq -r '[.devices | to_entries[] | select(.key | test("iOS")) | .value[] | select(.name | test("iPhone"))][0].udid')}
# The camera asks for the place; allowed beforehand, so no question covers the shutter.
xcrun simctl boot "$device" 2> /dev/null || true
xcrun simctl privacy "$device" grant location com.lucas.halden.ios 2> /dev/null || true
# Apple Photos too.
xcrun simctl privacy "$device" grant photos com.lucas.halden.ios 2> /dev/null || true
# A fresh simulator (as in the CI) may have no photos to import: one from a system icon. Only
# there, so a simulator used again and again doesn't fill up.
if [ -n "${CI:-}" ]; then
  sips -s format jpeg /System/Library/CoreServices/CoreTypes.bundle/Contents/Resources/GenericDocumentIcon.icns \
    --out "$work/sample.jpg" > /dev/null
  xcrun simctl addmedia "$device" "$work/sample.jpg"
fi
TEST_RUNNER_HALDEN_TEST_SERVER="127.0.0.1:$port" TEST_RUNNER_HALDEN_TEST_PASSWORD="$password" \
  xcodebuild test -project Halden.xcodeproj -scheme Halden -destination "id=$device" \
  -collect-test-diagnostics never CODE_SIGNING_ALLOWED=NO "$@"
