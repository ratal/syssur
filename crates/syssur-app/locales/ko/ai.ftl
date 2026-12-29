# AI 어시스턴트 채팅 및 공급자 설정 (ko)

ai-clear = 지우기
ai-undo = AI 실행 취소
ai-undo-tip = 마지막 AI 턴의 모든 모델 편집 내용 되돌리기
ai-settings-tip = 설정에서 AI 공급자, CLI 에이전트 또는 로컬 LLM 구성
ai-include-context = 컨텍스트 포함
ai-prompt-hint = Syssur AI에게 part, 포트, 요구사항, 상태 등의 편집을 요청하세요... (Enter로 전송, Shift+Enter로 줄바꿈)
ai-stop = 중지
ai-send = 전송
ai-empty-heading = Syssur AI에게 SysML v2 모델의 분석, 작성 또는 리팩터링을 요청하세요:
ai-starter-1 = 이 모델 아키텍처를 요약하고 경고나 오류 목록을 보여주세요.
ai-starter-2 = 출력 포트가 있는 새 Sensor 하위 시스템 part def를 추가하고 시스템에 연결해 주세요.
ai-starter-3 = 모든 요구사항을 점검하고 미충족 또는 위반된 제약 조건을 설명해 주세요.
ai-role-user = 사용자
ai-cli-debug-log = { $count ->
   *[other] CLI 디버그 로그 ({ $count }줄)
}

ai-detected-heading = 감지된 로컬 에이전트 및 공급자
ai-rescan = 다시 스캔
ai-scanning-hint = 설치된 CLI 에이전트, Ollama/LM Studio 및 환경 API 키를 검색하는 중...
ai-no-backends-hint = 로컬 CLI 에이전트 (claude, gemini, codex, opencode), 실행 중인 Ollama/LM Studio 또는 환경 API 키가 감지되지 않았습니다.
ai-detection-details = 감지 세부 정보
ai-active = 사용 중
ai-use = 사용
ai-provider-config = 공급자 구성
ai-provider-label = 공급자:
ai-cli-auth-hint = 이미 인증된 로컬 CLI 에이전트를 사용합니다 (API 키 불필요).
ai-cli-binary-label = CLI 실행 파일:
ai-model-override-label = 모델 재정의:
ai-default-cli-config-hint = 기본값 (CLI 에이전트 설정)
ai-extra-flags-label = 추가 플래그:
ai-extra-flags-hint = 공백으로 구분된 선택적 CLI 플래그
ai-base-url-label = 기본 URL:
ai-model-label = 모델:
ai-api-key-label = API 키:
ai-optional = 선택 사항
ai-show = 표시
ai-hide = 숨기기
ai-detected-env-var = 환경에서 { $var } 감지됨
ai-remember-api-key = API 키 기억하기
ai-max-steps-prefix = 최대 단계:
ai-no-key-local = 로컬 서버에는 API 키가 필요하지 않습니다
ai-save-settings = AI 설정 저장
ai-refresh = 새로고침
ai-refresh-tip = 이 CLI 에이전트 또는 공급자 API에서 사용 가능한 모델 조회
ai-available-models = 사용 가능한 모델:
ai-default-cli-config = 기본값 (CLI 설정)
ai-choose-model = 모델 선택
ai-context-length-label = 컨텍스트 길이:
ai-context-length-auto = 자동 (Ollama 기본값)
ai-context-length-tip = Ollama에 전송할 컨텍스트 창(num_ctx). 서버 기본값을 사용하려면 0 / 자동으로 설정하세요.
ai-allow-all-tools = 에이전트가 확인 없이 모든 도구를 실행하도록 허용
ai-allow-all-tools-tip = 작업 공간 사본 외부에서도 사용자 권한으로 셸 명령을 실행할 수 있습니다. 끄면 에이전트는 파일 편집만 할 수 있습니다.
