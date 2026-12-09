# Local Telegram photo test

The event manager accepts `TELEGRAM_MODE=enabled`, `TELEGRAM_BOT_TOKEN` and `TELEGRAM_CHAT_ID`. The file-based equivalents are `TELEGRAM_BOT_TOKEN_FILE` and `TELEGRAM_CHAT_ID_FILE`. A set file path takes precedence over that credential's environment value. Compose's Telegram override sets these paths to `/run/secrets/telegram_bot_token` and `/run/secrets/telegram_chat_id`. The two `TELEGRAM_HOST_*_FILE` variables below are Compose host file paths. File-based credentials stay out of the container environment. [Compose secrets](https://docs.docker.com/compose/how-tos/use-secrets)

Open the bot's Telegram chat and send `/start` if it is a private chat. For a group, make sure the bot is present and can post photos. Then run the following in a fresh **Git Bash terminal at the repository root**. Paste the token and chat ID only at the two hidden local prompts. The credential directory is in your Windows user profile and is excluded from the release.

```bash
set +x
setup_wolf_telegram_files() {
  local secret_dir windows_dir sid token chat
  umask 077
  secret_dir=$(mktemp -d "$(cygpath -u "$LOCALAPPDATA")/where-wolf-telegram.XXXXXXXX") || return
  windows_dir=$(cygpath -aw "$secret_dir") || return
  sid=$(MSYS2_ARG_CONV_EXCL='*' "$SYSTEMROOT/System32/whoami.exe" /user /fo csv /nh |
    tr -d '\r' | cut -d '"' -f4)
  [[ $sid == S-1-* ]] || return 1
  MSYS2_ARG_CONV_EXCL='*' "$SYSTEMROOT/System32/icacls.exe" "$windows_dir" \
    /inheritance:r /grant:r "*$sid:(OI)(CI)F" '*S-1-5-18:(OI)(CI)F' >/dev/null || return
  IFS= read -r -s -p 'Telegram bot token: ' token
  printf '\n' >&2
  IFS= read -r -s -p 'Telegram chat ID: ' chat
  printf '\n' >&2
  [[ -n $token && -n $chat ]] || return 1
  printf '%s\n' "$token" > "$secret_dir/telegram_bot_token"
  printf '%s\n' "$chat" > "$secret_dir/telegram_chat_id"
  export TELEGRAM_HOST_TOKEN_FILE="$(cygpath -am "$secret_dir/telegram_bot_token")"
  export TELEGRAM_HOST_CHAT_FILE="$(cygpath -am "$secret_dir/telegram_chat_id")"
}
setup_wolf_telegram_files && unset -f setup_wolf_telegram_files
```

In the same terminal, run the opt-in test with the existing Wolf-positive JPEG. The file from the approved dashboard review is already padded to 800 × 600. If that local generated copy is missing, recreate it from the original `test.jpg` with the optional command below. Pillow is used on Windows for this fixture preparation only.

```bash
fixture=services/dashboard/target/review/wolf-800x600.jpg
if [[ ! -f $fixture ]]; then
  mkdir -p "$(dirname "$fixture")"
  python -c "from PIL import Image,ImageOps; ImageOps.pad(Image.open('test.jpg').convert('RGB'),(800,600),color=(114,114,114)).save('$fixture',quality=85)"
fi
export TELEGRAM_TEST_JPEG="$(cygpath -am "$fixture")"
export DOCKER_CONTEXT=desktop-linux
wolf_test_project="where-wolf-telegram-test-$(date +%s)"
tg() {
  docker compose -p "$wolf_test_project" --env-file .env.example \
    -f compose.yaml -f compose.telegram.yaml -f compose.telegram-demo.yaml "$@"
}
tg config --quiet
tg up -d --no-build inference event-manager camera
tg exec -T event-manager sh -ec \
  'test -r /run/secrets/telegram_bot_token && test -r /run/secrets/telegram_chat_id'
telegram_test_endpoint="$(tg port event-manager 8003)"
curl -fsS "http://$telegram_test_endpoint/notifications"
```

Allow time for ARM64-emulated V3 to load and infer. Re-run the last command to check for Telegram's `photo_sent` outcome and speaker `disabled` mode, and confirm the photo arrived in Telegram. The isolated test uses one positive frame, a one-hour cooldown and one API attempt. It runs without a dashboard or sound-device mount. `text_sent` means the worker used its text fallback, so the photo test did not pass. [Telegram sendPhoto](https://core.telegram.org/bots/api#sendphoto)

```bash
tg logs --tail=60 camera event-manager
tg down
unset TELEGRAM_HOST_TOKEN_FILE TELEGRAM_HOST_CHAT_FILE TELEGRAM_TEST_JPEG
unset -f tg
```

`tg down` targets only the test project created above and preserves its gallery volume. The checked-in default keeps both workers disabled.
