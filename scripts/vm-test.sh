#!/usr/bin/env bash
set -euo pipefail

die() {
  printf 'vm-test.sh: Fehler: %s\n' "$*" >&2
  exit 1
}

VM_NAME="${VM_NAME:-primephotos-vm}"
VM_SSH_KEY="${VM_SSH_KEY:-$HOME/.ssh/primephotos_vm_ed25519}"
VM_USER="${VM_USER:-admin}"
VM_BUNDLE_ID="${VM_BUNDLE_ID:-de.reisinger.prime-photos}"
VM_APP_NAME="${VM_APP_NAME:-Prime Photos}"
if [[ ! "$VM_APP_NAME" =~ ^[A-Za-z0-9\ ._()-]+$ ]]; then
  die "VM_APP_NAME darf nur Buchstaben, Ziffern, Leerzeichen, Punkt, Unterstrich, Klammern und Bindestrich enthalten."
fi
VM_TIMEOUT_SECONDS="${VM_TIMEOUT_SECONDS:-180}"
VM_START_TIMEOUT_SECONDS="${VM_START_TIMEOUT_SECONDS:-30}"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
VM_LOG="$HOME/.primephotos-vm.log"
APP_BUNDLE="$REPO_ROOT/target/dist/Prime Photos.app"
SSH_CONNECT_TIMEOUT_SECONDS="${VM_SSH_CONNECT_TIMEOUT_SECONDS:-5}"
SSH_OPTIONS=(
  -i "$VM_SSH_KEY"
  -o IdentitiesOnly=yes
  -o BatchMode=yes
  -o "ConnectTimeout=$SSH_CONNECT_TIMEOUT_SECONDS"
)

usage() {
  cat <<'USAGE'
Usage:
  scripts/vm-test.sh up
  scripts/vm-test.sh down
  scripts/vm-test.sh status
  scripts/vm-test.sh deploy [--skip-build]
  scripts/vm-test.sh ui-tree [--max-depth N]
  scripts/vm-test.sh click --query TEXT [--role ROLE] [--identifier ID]
  scripts/vm-test.sh type --query TEXT --value TEXT
  scripts/vm-test.sh screenshot [--out LOCAL_PATH]
  scripts/vm-test.sh check

Environment overrides:
  VM_NAME, VM_SSH_KEY, VM_USER, VM_BUNDLE_ID, VM_APP_NAME
  VM_TIMEOUT_SECONDS, VM_START_TIMEOUT_SECONDS,
  VM_SSH_CONNECT_TIMEOUT_SECONDS
USAGE
}

fail_usage() {
  usage >&2
  exit 2
}

require_command() {
  command -v "$1" >/dev/null 2>&1 || die "Benötigtes Programm nicht gefunden: $1"
}

remote_target() {
  printf '%s@%s' "$VM_USER" "$1"
}

get_vm_ip() {
  local output
  output="$(tart ip "$VM_NAME" 2>/dev/null)" || return 1
  printf '%s\n' "$output" | awk 'NF { print $1; exit }'
}

vm_is_running() {
  local listing
  listing="$(tart list 2>/dev/null)" || return 1
  printf '%s\n' "$listing" |
    awk -v vm="$VM_NAME" 'NR > 1 && $2 == vm && $NF == "running" { found = 1 } END { exit !found }'
}

ssh_probe() {
  local ip="$1"
  ssh "${SSH_OPTIONS[@]}" "$(remote_target "$ip")" true >/dev/null 2>&1
}

# Quote each argument for the remote shell. ssh passes the assembled command to
# the guest's login shell, so arguments must not be joined without escaping.
remote_exec() {
  local ip="$1"
  shift
  local command=""
  local argument quoted
  for argument in "$@"; do
    printf -v quoted '%q' "$argument"
    command+="${command:+ }$quoted"
  done
  ssh "${SSH_OPTIONS[@]}" "$(remote_target "$ip")" "$command"
}

# Invoke the helper at its fixed guest-side location without expanding $HOME on
# the host.
remote_helper() {
  local ip="$1"
  shift
  local command='"$HOME/ax-helper"'
  local argument quoted
  for argument in "$@"; do
    printf -v quoted '%q' "$argument"
    command+=" $quoted"
  done
  ssh "${SSH_OPTIONS[@]}" "$(remote_target "$ip")" "$command"
}

remote_shell() {
  local ip="$1"
  local command="$2"
  ssh "${SSH_OPTIONS[@]}" "$(remote_target "$ip")" "$command"
}

LAST_AX_VALIDATION_ERROR=""
validate_ax_tree() {
  local json="$1"
  local output
  if output="$(printf '%s\n' "$json" | python3 -c '
import json
import sys

def reject(message):
    print(f"AX-JSON ungültig: {message}", file=sys.stderr)
    raise SystemExit(1)

try:
    payload = json.load(sys.stdin)
except (json.JSONDecodeError, UnicodeDecodeError) as error:
    reject(f"JSON konnte nicht gelesen werden ({error})")

root = payload.get("tree") if isinstance(payload, dict) else None
if not isinstance(root, dict):
    reject("tree fehlt oder ist kein Objekt")
if not isinstance(root.get("children"), list) or not root["children"]:
    reject("tree.children fehlt oder ist leer; Accessibility/TCC und App-Fenster prüfen")

stack = [root]
while stack:
    node = stack.pop()
    if not isinstance(node, dict):
        continue
    if node.get("role") == "AXWindow":
        print("AX-Baum enthält ein AXWindow.")
        raise SystemExit(0)
    children = node.get("children")
    if isinstance(children, list):
        stack.extend(children)

reject("kein AXWindow im Accessibility-Baum gefunden; Accessibility/TCC und App-Fenster prüfen")
' 2>&1)"; then
    LAST_AX_VALIDATION_ERROR=""
    return 0
  fi
  LAST_AX_VALIDATION_ERROR="$output"
  return 1
}

require_vm_ssh() {
  local ip
  ip="$(get_vm_ip)" || true
  [[ -n "$ip" ]] || die "Tart liefert keine IP für '$VM_NAME'. Starte oder prüfe die VM mit '$0 up'."
  ssh_probe "$ip" || die "SSH zur VM $ip nicht erreichbar (Key: $VM_SSH_KEY)."
  printf '%s' "$ip"
}

wait_for_vm_ssh() {
  local elapsed ip=""
  for ((elapsed = 0; elapsed < VM_TIMEOUT_SECONDS; elapsed += 2)); do
    ip="$(get_vm_ip)" || ip=""
    if [[ -n "$ip" ]] && ssh_probe "$ip"; then
      printf '%s' "$ip"
      return 0
    fi
    sleep 2
  done
  printf 'vm-test.sh: Fehler: VM %s wurde nach %ss nicht per Tart-IP und SSH erreichbar.\n' \
    "$VM_NAME" "$VM_TIMEOUT_SECONDS" >&2
  printf 'Prüfe `tart list`, `tart ip %s` und das Log %s.\n' "$VM_NAME" "$VM_LOG" >&2
  return 1
}

command_up() {
  require_command tart
  local was_running=0
  if vm_is_running; then
    was_running=1
    printf 'VM %s läuft bereits; prüfe IP und SSH.\n' "$VM_NAME"
  else
    printf 'Starte VM %s headless (--no-graphics); Log: %s\n' "$VM_NAME" "$VM_LOG"
    nohup tart run --no-graphics "$VM_NAME" >"$VM_LOG" 2>&1 </dev/null &
  fi

  local ip
  ip="$(wait_for_vm_ssh)" || return 1
  if ((was_running)); then
    printf 'VM %s ist erreichbar: IP %s, SSH ok.\n' "$VM_NAME" "$ip"
  else
    printf 'VM %s gestartet und erreichbar: IP %s, SSH ok.\n' "$VM_NAME" "$ip"
  fi
}

command_down() {
  require_command tart
  if tart stop "$VM_NAME"; then
    printf 'VM %s sauber gestoppt.\n' "$VM_NAME"
  else
    die "Tart konnte VM '$VM_NAME' nicht stoppen."
  fi
}

command_status() {
  require_command tart
  local listing ip permissions accessibility screen_recording
  listing="$(tart list 2>&1)" || {
    printf 'Tart-Liste nicht verfügbar:\n%s\n' "$listing"
    return 0
  }
  printf 'Tart:\n'
  printf '%s\n' "$listing" |
    awk -v vm="$VM_NAME" 'NR == 1 || $2 == vm { print; found = 1 } END { if (!found) print "(VM nicht gelistet)" }'

  ip="$(get_vm_ip)" || ip=""
  if [[ -z "$ip" ]]; then
    printf 'IP: nicht verfügbar\nSSH: nicht erreichbar\nax-helper: nicht geprüft (keine IP)\n'
    return 0
  fi
  printf 'IP: %s\n' "$ip"
  if ! ssh_probe "$ip"; then
    printf 'SSH: nicht erreichbar\nax-helper: nicht geprüft (SSH nicht erreichbar)\n'
    return 0
  fi
  printf 'SSH: erreichbar\n'

  if permissions="$(remote_helper "$ip" check-permissions 2>&1)"; then
    accessibility="$(printf '%s\n' "$permissions" |
      awk -F: '/^[[:space:]]*"accessibility"[[:space:]]*:/ { gsub(/[[:space:],]/, "", $2); print $2; exit }')"
    screen_recording="$(printf '%s\n' "$permissions" |
      awk -F: '/^[[:space:]]*"screenRecording"[[:space:]]*:/ { gsub(/[[:space:],]/, "", $2); print $2; exit }')"
    printf 'ax-helper: Accessibility=%s, Screen Recording=%s\n' \
      "${accessibility:-unbekannt}" "${screen_recording:-unbekannt}"
  else
    printf 'ax-helper: nicht verfügbar (%s)\n' "$permissions"
  fi
}

wait_for_app_and_tree() {
  local ip="$1"
  local bundle_id="$2"
  local elapsed process tree
  LAST_APP_PROCESS=""
  LAST_APP_TREE=""
  LAST_AX_VALIDATION_ERROR=""
  for ((elapsed = 0; elapsed < VM_START_TIMEOUT_SECONDS; elapsed += 2)); do
    process="$(remote_exec "$ip" /usr/bin/pgrep -x prime-photos 2>/dev/null)" || process=""
    if [[ -n "$process" ]]; then
      if tree="$(remote_helper "$ip" tree --bundle-id "$bundle_id" --max-depth 3 2>&1)"; then
        if validate_ax_tree "$tree"; then
          LAST_APP_PROCESS="$process"
          LAST_APP_TREE="$tree"
          return 0
        fi
      else
        LAST_AX_VALIDATION_ERROR="$tree"
      fi
      LAST_APP_TREE="$tree"
    fi
    sleep 2
  done
  return 1
}

try_app_start() {
  local ip="$1"
  local app_path="$2"
  local route="$3"
  local uid=""
  local output=""

  if [[ "$route" == "ssh-open" ]]; then
    if output="$(remote_exec "$ip" /usr/bin/open -n -a "$app_path" 2>&1)"; then
      printf 'VM-Startversuch (%s): open wurde angenommen.\n' "$route"
    else
      printf 'VM-Startversuch (%s) lieferte Fehler: %s\n' "$route" "$output" >&2
    fi
  else
    uid="$(remote_shell "$ip" '/usr/bin/id -u' 2>&1)" || {
      printf 'VM-Startversuch (%s) abgebrochen: UID nicht ermittelbar (%s).\n' \
        "$route" "$uid" >&2
      return 1
    }
    if output="$(remote_exec "$ip" /bin/launchctl asuser "$uid" /usr/bin/open -n -a "$app_path" 2>&1)"; then
      printf 'VM-Startversuch (%s): launchctl asuser/open wurde angenommen.\n' "$route"
    else
      printf 'VM-Startversuch (%s) lieferte Fehler: %s\n' "$route" "$output" >&2
    fi
  fi

  if wait_for_app_and_tree "$ip" "$VM_BUNDLE_ID"; then
    printf 'Prozess in der VM: PID %s (prime-photos)\n' "$LAST_APP_PROCESS"
    printf 'Accessibility-Baum: AXWindow semantisch bestätigt.\n'
    return 0
  fi
  return 1
}

command_deploy() {
  local skip_build=0
  if (($# > 1)); then
    fail_usage
  fi
  if (($# == 1)); then
    [[ "$1" == "--skip-build" ]] || fail_usage
    skip_build=1
  fi

  command -v python3 >/dev/null 2>&1 ||
    die "python3 wird für die AX-Baumvalidierung benötigt (macOS: Xcode Command Line Tools)."

  require_command tart
  require_command ssh
  require_command rsync
  require_command scp

  if ((skip_build)); then
    printf 'Baue Bundle nicht neu (SKIP_BUILD=1): packaging/make-app.sh\n'
    (cd "$REPO_ROOT" && SKIP_BUILD=1 ./packaging/make-app.sh)
  else
    printf 'Baue Host-Bundle: packaging/make-app.sh\n'
    (cd "$REPO_ROOT" && ./packaging/make-app.sh)
  fi
  [[ -d "$APP_BUNDLE" ]] || die "Build erfolgreich beendet, Bundle fehlt: $APP_BUNDLE"

  local ip vm_home remote_parent app_path staging_path target rsync_shell quoted_binary
  ip="$(require_vm_ssh)"
  vm_home="$(remote_shell "$ip" 'printf "%s\n" "$HOME"')" ||
    die "Konnte HOME des VM-Benutzers nicht ermitteln."
  vm_home="${vm_home//$'\n'/}"
  [[ -n "$vm_home" ]] || die "Leeres HOME für VM-Benutzer $VM_USER."
  [[ "$VM_APP_NAME" != */* && "$VM_APP_NAME" != "." && "$VM_APP_NAME" != ".." ]] ||
    die "VM_APP_NAME muss ein einfacher App-Name ohne Slash sein."
  remote_parent="$vm_home/Applications"
  app_path="$remote_parent/$VM_APP_NAME.app"
  staging_path="$remote_parent/.prime-photos-deploy-staging.app"
  target="$(remote_target "$ip")"

  printf 'Beende laufende VM-Instanz (falls vorhanden) und ersetze das Bundle.\n'
  remote_exec "$ip" /usr/bin/pkill -x prime-photos >/dev/null 2>&1 || true
  local elapsed
  for ((elapsed = 0; elapsed < 10; elapsed += 1)); do
    if ! remote_exec "$ip" /usr/bin/pgrep -x prime-photos >/dev/null 2>&1; then
      break
    fi
    sleep 1
  done
  if remote_exec "$ip" /usr/bin/pgrep -x prime-photos >/dev/null 2>&1; then
    die "Die App in der VM ließ sich nicht beenden; Bundle wird nicht überschrieben."
  fi

  remote_exec "$ip" /bin/mkdir -p "$remote_parent"
  remote_exec "$ip" /bin/rm -rf "$staging_path"
  remote_exec "$ip" /bin/mkdir -p "$staging_path"
  printf -v rsync_shell 'ssh -i %q -o IdentitiesOnly=yes -o BatchMode=yes -o ConnectTimeout=%s' \
    "$VM_SSH_KEY" "$SSH_CONNECT_TIMEOUT_SECONDS"
  printf 'rsync-Staging-Ziel: %s:%s/\n' "$target" "$staging_path"
  # Keep the whole remote spec as one local argument. Escaping spaces inside
  # the path would make OpenRSYNC treat the backslash as part of the filename.
  rsync --archive --delete --rsh="$rsync_shell" "$APP_BUNDLE/" "$target:$staging_path/"
  printf -v quoted_binary '%q' "$staging_path/Contents/MacOS/prime-photos"
  remote_shell "$ip" "test -x $quoted_binary" ||
    die "Das Staging-Bundle enthält kein ausführbares Contents/MacOS/prime-photos."
  remote_exec "$ip" /bin/rm -rf "$app_path"
  remote_exec "$ip" /bin/mv "$staging_path" "$app_path"
  printf 'Bundle in der VM ersetzt: %s\n' "$app_path"

  if try_app_start "$ip" "$app_path" ssh-open; then
    printf 'VM-Startweg: SSH → open -n -a (Gast, nicht Host).\n'
    return 0
  fi
  printf 'Der erste VM-Startweg lieferte keinen Prozess mit AX-Baum; versuche genau einen Fallback.\n' >&2
  if try_app_start "$ip" "$app_path" launchctl-asuser; then
    printf 'VM-Startweg: SSH → launchctl asuser <uid> open -n -a (Gast, nicht Host).\n'
    return 0
  fi

  printf 'vm-test.sh: Fehler: App-Start in der VM nicht verifiziert.\n' >&2
  printf 'Probiert: 1) SSH-open -n -a %s; 2) launchctl asuser <uid> open -n -a %s.\n' \
    "$app_path" "$app_path" >&2
  printf 'In beiden Fällen fehlte mindestens der Prozess prime-photos oder ein AXWindow im JSON-Baum.\n' >&2
  if [[ -n "${LAST_AX_VALIDATION_ERROR:-}" ]]; then
    printf 'AX-Validierung: %s\n' "$LAST_AX_VALIDATION_ERROR" >&2
  fi
  if [[ -n "${LAST_APP_TREE:-}" ]]; then
    printf 'Letzte AX-Ausgabe:\n%s\n' "$LAST_APP_TREE" >&2
  fi
  return 1
}

command_ui_tree() {
  local max_depth=""
  if (($# == 2)) && [[ "$1" == "--max-depth" && "$2" =~ ^[0-9]+$ ]]; then
    max_depth="$2"
  elif (($# != 0)); then
    fail_usage
  fi
  local ip
  ip="$(require_vm_ssh)"
  if [[ -n "$max_depth" ]]; then
    remote_helper "$ip" tree --bundle-id "$VM_BUNDLE_ID" --max-depth "$max_depth"
  else
    remote_helper "$ip" tree --bundle-id "$VM_BUNDLE_ID"
  fi
}

command_action() {
  local action="$1"
  shift
  local query="" value="" role="" identifier=""
  local saw_query=0 saw_value=0 saw_role=0 saw_identifier=0
  while (($#)); do
    case "$1" in
      --query)
        (($# >= 2)) || fail_usage
        ((saw_query == 0)) || fail_usage
        query="$2"
        saw_query=1
        shift 2
        ;;
      --value)
        (($# >= 2)) || fail_usage
        ((saw_value == 0)) || fail_usage
        value="$2"
        saw_value=1
        shift 2
        ;;
      --role)
        (($# >= 2)) || fail_usage
        ((saw_role == 0)) || fail_usage
        role="$2"
        saw_role=1
        shift 2
        ;;
      --identifier)
        (($# >= 2)) || fail_usage
        ((saw_identifier == 0)) || fail_usage
        identifier="$2"
        saw_identifier=1
        shift 2
        ;;
      *)
        fail_usage
        ;;
    esac
  done

  ((saw_query == 1)) && [[ -n "$query" ]] || fail_usage
  if [[ "$action" == "setValue" ]]; then
    ((saw_value == 1)) || fail_usage
  else
    ((saw_value == 0)) || fail_usage
  fi

  local ip
  ip="$(require_vm_ssh)"
  local -a arguments=(
    action --bundle-id "$VM_BUNDLE_ID" --query "$query"
  )
  ((saw_role)) && arguments+=(--role "$role")
  ((saw_identifier)) && arguments+=(--identifier "$identifier")
  arguments+=(--action "$action")
  ((saw_value)) && arguments+=(--value "$value")
  remote_helper "$ip" "${arguments[@]}"
}

command_screenshot() {
  local output=""
  if (($# == 2)) && [[ "$1" == "--out" && -n "$2" ]]; then
    output="$2"
  elif (($# != 0)); then
    fail_usage
  fi
  if [[ -z "$output" ]]; then
    output="$REPO_ROOT/.vm-artifacts/screenshot-$(date '+%Y%m%d-%H%M%S').png"
  fi

  local ip remote_path local_path local_dir size
  ip="$(require_vm_ssh)"
  remote_path="/tmp/prime-photos-vm-screenshot-$$-$(date '+%s').png"
  if [[ "$output" == /* ]]; then
    local_path="$output"
  else
    local_path="$(pwd -P)/$output"
  fi
  local_dir="$(dirname "$local_path")"
  mkdir -p "$local_dir"

  remote_helper "$ip" screenshot --out "$remote_path"
  scp "${SSH_OPTIONS[@]}" "$(remote_target "$ip"):$remote_path" "$local_path"
  remote_exec "$ip" /bin/rm -f "$remote_path" >/dev/null 2>&1 || true
  size="$(wc -c <"$local_path" | tr -d '[:space:]')"
  printf 'Screenshot: %s (%s bytes)\n' "$local_path" "$size"
}

main() {
  (($# > 0)) || fail_usage
  case "$1" in
    -h|--help)
      usage >&2
      exit 2
      ;;
    up)
      (($# == 1)) || fail_usage
      command_up
      ;;
    down)
      (($# == 1)) || fail_usage
      command_down
      ;;
    status)
      (($# == 1)) || fail_usage
      command_status
      ;;
    deploy)
      shift
      command_deploy "$@"
      ;;
    ui-tree)
      shift
      command_ui_tree "$@"
      ;;
    click)
      shift
      command_action AXPress "$@"
      ;;
    type)
      shift
      command_action setValue "$@"
      ;;
    screenshot)
      shift
      command_screenshot "$@"
      ;;
    check)
      (($# == 1)) || fail_usage
      local ip
      ip="$(require_vm_ssh)"
      remote_helper "$ip" check-permissions
      ;;
    *)
      fail_usage
      ;;
  esac
}

main "$@"
