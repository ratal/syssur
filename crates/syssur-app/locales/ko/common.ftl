# 일반 메뉴, 도구 모음, 뷰, 설정, 대화상자 및 상태 메시지 (ko)

project = 프로젝트
rover-system = 로버 시스템
doorbell-system = 도어벨 시스템 (튜토리얼)
new-blank-project = 새 빈 프로젝트
toggle-explorer = 탐색기
toggle-inspector = 인스펙터
toggle-ai = AI 어시스턴트
sync-and-git = 동기화 & Git

general = 일반
interconnection = 상호 연결
action-flow = 액션 흐름
state-transition = 상태
sequence = 시퀀스
geometry = 형상
grid = 그리드
browser = 브라우저

interchange = 상호 교환 (.kpar / JSON / XMI)
auto-layout = 자동 레이아웃
save-layout = 레이아웃 저장
reset-wire-routing = 배선 경로 재설정
orientation-tb = 상하
orientation-lr = 좌우
palette = 팔레트
wire = 배선:
fit = 화면 맞춤
format = 서식 지정

connect = 연결
disconnect = 연결 해제
commit-git-snapshot = Git 스냅샷 커밋
settings = 설정
online = 온라인
syncing = 동기화 중
offline = 오프라인
undo = 실행 취소
redo = 다시 실행
cmd = 명령:
diagnostics = 진단
history = 기록

tab-explorer = 모델 탐색기
tab-diagram = SysML v2 다이어그램
tab-details = 세부 정보
tab-code-editor = .sysml 코드
tab-ai = AI
tab-traceability = 추적성
tab-verification = 검증

display-and-hidpi = 디스플레이 및 HiDPI 배율
auto-hidpi = 자동 HiDPI 보정
detected-dpi = OS 기본 DPI 배율
ui-scale = UI 확대 배율
base-font-size = 기본 글꼴 크기 (pt)
language = 언어
language-auto = 시스템 기본값
reset-defaults = 기본값 복원
close = 닫기

rename-title = 요소 이름 바꾸기
apply = 적용
cancel = 취소

status-imported-files = { $count ->
   *[other] 모델 파일 { $count }개를 가져왔습니다
}
status-saved-files = { $count ->
   *[other] 파일 { $count }개를 { $target }에 저장했습니다
}

save-to-target-tip = { $target }에 저장 (Ctrl+S)
save-model-tip = 모델 저장... (Ctrl+S)
sync-display-name = 표시 이름:
sync-your-name-hint = 사용자 이름
sync-ws-url = 서버 WebSocket URL:
sync-git-requested = Git 스냅샷 커밋을 요청했습니다...
sync-peer-file = 파일
sync-peer-view = 뷰
sync-peer-selected = 선택됨
status-ready = 준비됨

split-pkg-subtitle = 패키지: { $pkg } (원본: { $file })
split-pkg-new-file = 새 작업 공간 파일 (.sysml):
split-pkg-browse = 찾아보기...
split-pkg-add-import = 상위 패키지에 `private import { $pkg }::*;` 추가
split-pkg-preserve-imports = 상위 파일/패키지의 import 유지
split-pkg-switch-file = 편집기의 활성 파일을 새 파일로 전환
split-pkg-save-disk = 새 파일을 즉시 디스크에 저장
split-pkg-disk-path = 디스크 경로: { $path }

view-textual = 텍스트 표기
view-textual-tip = 표준 SysML v2 텍스트 표기법으로 보기 (Views::asTextualNotation)
view-flip-orientation-tip = 상하 / 좌우 방향 전환
view-save-layout-view-tip = 노드 위치, 크기, 포트 및 배선을 이 .sysml 뷰의 @DiagramLayout으로 저장
view-save-layout-root-tip = 이 루트를 노출하는 새 SysML view 블록을 만들고 @DiagramLayout을 .sysml에 저장
export-menu = 내보내기...
export-save-svg = SVG 저장...
export-save-png = PNG 저장...
export-save-puml = PlantUML (.puml) 저장...
export-save-mermaid = Mermaid (.mmd) 저장...
export-copy-svg = SVG 복사
export-copy-puml = PlantUML 복사
export-copy-mermaid = Mermaid 복사
export-theme-label = 테마:
export-theme-light = 라이트
export-theme-dark = 다크
cjk-font-loading = CJK 글꼴 불러오는 중...
cjk-font-unavailable = CJK 글꼴을 사용할 수 없습니다 (Noto Sans CJK를 설치하거나 fonts/에 배치하세요)
theme-appearance = 모양
theme-label = 테마
theme-dark = 다크
theme-light = 라이트
theme-toggle-tip = 다크 / 라이트 테마 전환

rail-explorer = 모델 탐색기
rail-traceability = 추적성
rail-verification = 검증
rail-ai = AI 어시스턴트
rail-settings = 설정

cmd-pal-trigger = 요소, 뷰 및 명령 검색…  (Ctrl+K)
cmd-pal-hint = 요소, 뷰 또는 작업을 검색하세요 (빠른 CLI: `> part x : T`)…
cmd-pal-empty = 일치하는 요소, 뷰 또는 명령이 없습니다
cmd-pal-kind-action = 작업
cmd-pal-kind-view = 뷰
cmd-pal-kind-cli = 빠른 CLI
cmd-pal-act-toggle-theme = 다크 / 라이트 테마 전환
cmd-pal-act-toggle-focus = 캔버스 선택 포커스 모드 전환
cmd-pal-act-toggle-ports = 포트 라벨 표시 전환
cmd-pal-act-toggle-explorer = 모델 탐색기 표시/숨기기
cmd-pal-act-toggle-inspector = 인스펙터 패널 표시/숨기기
cmd-pal-act-open-verification = 검증 대시보드 열기
cmd-pal-act-open-traceability = 추적성 매트릭스 열기
cmd-pal-act-open-ai = AI 어시스턴트 열기
cmd-pal-act-open-settings = 설정 열기

hud-zoom-in-tip = 확대
hud-zoom-out-tip = 축소
hud-zoom-reset-tip = 확대/축소 100%로 재설정
hud-fit-tip = 화면에 다이어그램 맞추기
hud-focus = 포커스
hud-focus-tip = 포커스 모드: 요소 선택 시 관련 없는 연결선 흐리게 표시
hud-ports = 포트
hud-ports-tip = 포트 이름 표시/숨기기 (45% 미만 확대 시 자동 숨김)
hud-help-tip = 캔버스 탐색 및 단축키
hud-help-title = 캔버스 단축키
hud-help-pan = 배경 드래그 / 가운데 버튼 드래그: 캔버스 이동
hud-help-zoom = 마우스 휠: 커서 기준 확대/축소
hud-help-move = 노드 드래그: 블록 이동
hud-help-multiselect = Ctrl/Shift+클릭 또는 배경 드래그: 다중 선택
hud-help-wire = Shift+포트 -> 포트 드래그: 배선 연결
hud-help-palette = Ctrl+K: 명령 및 심볼 팔레트 열기
hud-banner-wiring = { $node }.{ $port }에서 배선 중 ({ $kind }): 대상 포트를 클릭 (Esc로 취소)
hud-banner-rel = { $rel } 연결 중: 대상 노드를 클릭 (Esc로 취소)
hud-banner-tool = 도구: { $tool } (캔버스 또는 컨테이너를 클릭, Esc로 취소)
hud-banner-selected = 선택됨: { $count }개 노드 (드래그하여 이동, Esc로 해제)
alm-sync = ALM 동기화
alm-sync-tip = Codebeamer, OSLC 또는 ReqIF와 요구사항 및 제약조건 동기화
alm-tab-connection = 연결 및 트래커
alm-tab-preview = 변경 미리보기 및 충돌
alm-provider = 공급자:
alm-base-url = 서버 / 카탈로그 URL:
alm-project-id = 프로젝트 ID:
alm-auth-mode = 인증 방식:
alm-username = 사용자 이름:
alm-password = 비밀번호:
alm-token = Bearer 토큰:
alm-remember-creds = 자격 증명 로컬 저장
alm-test-connection = 연결 테스트 및 트래커 불러오기
alm-trackers-heading = 트래커 매핑
alm-add-tracker = + 트래커 추가
alm-direction = 동기화 방향:
alm-preview-diff = 차이 미리보기
alm-apply-sync = 선택 항목 적용
alm-reqif-import = ReqIF 가져오기...
alm-reqif-export = ReqIF 내보내기...
cmd-pal-act-open-alm = ALM / Codebeamer 동기화 열기
recent-workspaces = 최근 작업 공간
recent-workspaces-empty = (최근 작업 공간 없음)
clear-recent-workspaces = 최근 목록 지우기
alm-discover-fields = 필드 조회
alm-oauth-sign-in = SSO로 로그인
alm-auth-url = 인증 URL:
alm-token-url = 토큰 URL:
alm-client-id = 클라이언트 ID:
alm-scopes = 범위:
about-heading = Syssur 정보
about-version = 버전:
about-commit = 커밋:
about-build-date = 빌드 날짜:
about-runtime = 런타임:
about-copy-info = 버전 정보 복사
about-copied = 버전 정보가 클립보드에 복사되었습니다
