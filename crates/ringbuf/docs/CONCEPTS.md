# Atomic Ring Buffer 구현 과정에서 다룬 핵심 개념

## 1단계: 데이터 구조 설계

| 개념 | Rust 기능 | 설명 |
|------|----------|------|
| 제네릭 타입 | `struct RingBuf<T>` | 임의의 타입 T를 담을 수 있는 구조체 정의 |
| 원자적 정수 | `AtomicUsize` | 여러 스레드에서 동시에 읽고 쓸 수 있는 정수 타입. `usize` 대신 사용 |
| 스레드 안전성 트레이트 | `Send`, `Sync` | `Send`: 소유권을 다른 스레드로 이동 가능. `Sync`: 공유 참조(`&T`)를 다른 스레드에서 접근 가능. 모든 필드가 해당 트레이트를 구현하면 구조체도 자동 구현(auto trait) |
| 연관 함수 vs 메서드 | `::` vs `.` | `RingBuf::<i32>::new()` — 타입에 호출(인스턴스 불필요). `buf.push()` — 인스턴스에 호출(`self` 필요) |
| Turbofish 문법 | `::<T>` | 표현식 위치에서 제네릭 타입을 명시할 때 사용. `RingBuf::<i32>::new(4)` |

## 2단계: 환형(Wrap-around) 로직

| 개념 | Rust 기능 | 설명 |
|------|----------|------|
| 비트마스크 최적화 | `&` 연산자 | `index & (capacity - 1)`은 `index % capacity`와 동일하지만 나눗셈보다 빠름. capacity가 2의 거듭제곱일 때만 성립 |
| 2의 거듭제곱 검증 | `n & (n - 1) == 0` | 비트 트릭으로 한 줄 검증. `n > 0`인 조건도 함께 필요 |

## 3단계: Full/Empty 조건 판별

| 개념 | Rust 기능 | 설명 |
|------|----------|------|
| 단조 증가 방식 | head, tail을 wrap 없이 증가 | head와 tail을 0~capacity 범위로 제한하지 않고 계속 증가시킴. 실제 슬롯 접근 시에만 `wrap()` 적용 |
| empty 조건 | `head == tail` | 쓴 만큼 읽었으므로 남은 요소 없음 |
| full 조건 | `head - tail == capacity` | 읽지 않은 요소가 capacity만큼 쌓임 |
| Atomic load | `AtomicUsize::load(Ordering)` | 원자적 변수의 현재 값을 읽음. Ordering으로 메모리 순서 지정 |
| 한 칸 비우는 방식과의 비교 | — | wrap된 인덱스 저장 방식에서는 `head == tail`이 empty인지 full인지 구분 불가 → 슬롯 1개 낭비. 단조 증가 방식은 이 문제 없음 |

## 4단계: Lock-free Push/Pop

| 개념 | Rust 기능 | 설명 |
|------|----------|------|
| SPSC 패턴 | — | Single-Producer, Single-Consumer. head는 Producer만, tail은 Consumer만 쓰기 때문에 CAS(Compare-And-Swap) 불필요 |
| 쓰기 순서 보장 | 데이터 쓰기 → 포인터 증가 | 순서가 바뀌면 Consumer가 아직 안 쓰인 슬롯을 읽을 수 있음 |
| fetch_add | `AtomicUsize::fetch_add(1, Ordering)` | 원자적으로 값을 증가시키고 이전 값을 반환 |
| Result 반환 | `Result<T, String>` | full일 때 push, empty일 때 pop이 에러를 반환 |
| 미사용 Result 처리 | `let _ = expr;` | Result를 의도적으로 버릴 때 경고 방지 |
| Vec 초기화 | `vec![T::default(); n]` | `Vec::with_capacity(n)`은 메모리만 예약(`len == 0`). 인덱스 접근하려면 `len == capacity`로 초기화 필요 |
| Default 트레이트 | `T: Default` | `T::default()`로 기본값 생성. `vec![T::default(); n]`에 필요 |

## 5단계: unsafe와 UnsafeCell

| 개념 | Rust 기능 | 설명 |
|------|----------|------|
| Interior Mutability | `UnsafeCell<T>` | `&self`(불변 참조)만으로 내부 값을 변경할 수 있게 하는 가장 원시적인 빌딩 블록. `Cell`, `RefCell`, `Mutex`, `Atomic` 모두 내부적으로 사용 |
| 원시 포인터 | `*mut T` | `UnsafeCell::get()`이 반환. `&T`/`&mut T`(컴파일러 보증)와 달리 안전성 보장 없음. 역참조 시 `unsafe` 필요 |
| unsafe 블록 | `unsafe { ... }` | "컴파일러 대신 프로그래머가 안전성을 보장한다"는 계약. `// SAFETY:` 주석으로 근거 명시가 관례 |
| MaybeUninit | `MaybeUninit<T>` | 초기화되지 않은 상태를 타입으로 표현. `Default` 트레이트 바운드 제거 가능. `assume_init()`으로 값 추출 |
| ptr::write / ptr::read | `pointer.write(val)`, `pointer.read()` | move/clone 없이 원시 포인터를 통해 값을 쓰고 읽음. `Clone` 트레이트 바운드 제거 가능 |
| Box<[T]> | `Vec<T>::into_boxed_slice()` | 힙 할당된 고정 크기 슬라이스. Vec과 달리 크기 변경 메서드가 없어 "고정 크기" 의도를 타입으로 강제 |
| Interior Mutability 계층 | — | `Cell`(단일 스레드, Copy) → `RefCell`(단일 스레드, 런타임 검사) → `Atomic`(멀티 스레드, 정수) → `Mutex`/`RwLock`(멀티 스레드, 임의 타입) → `UnsafeCell`(직접 보장) |

## 6단계: 메모리 오더링(Memory Ordering)

| 개념 | Rust 기능 | 설명 |
|------|----------|------|
| Relaxed | `Ordering::Relaxed` | 원자성만 보장, 순서 보장 없음. 자기 스레드만 쓰는 변수를 읽을 때 사용 |
| Release | `Ordering::Release` | store에 사용. 이 store 이전의 **모든** 메모리 쓰기(다른 변수 포함)가 먼저 보임을 보장. Producer가 데이터 쓰기 후 head를 올릴 때 사용 |
| Acquire | `Ordering::Acquire` | load에 사용. 상대방이 Release로 쓴 값과 그 이전의 모든 쓰기를 볼 수 있음. Consumer가 head를 읽어 데이터 존재 여부를 확인할 때 사용 |
| SeqCst | `Ordering::SeqCst` | 가장 엄격. 모든 스레드가 동일한 전역 순서를 관측. 3개 이상 스레드 간 순서 관계가 필요할 때 사용. SPSC에서는 불필요 |
| Acquire-Release 쌍 | Release store ↔ Acquire load | 쌍으로 동작하여 happens-before 관계를 형성. Producer의 Release가 "밀어내고", Consumer의 Acquire가 "끌어온다" |
| 코드 순서 ≠ 관측 순서 | — | 컴파일러 최적화 및 CPU 명령어 재배치로 코드 순서와 다른 코어에서의 관측 순서가 다를 수 있음. 특히 ARM(Apple Silicon)에서 발생 |
| 마커 트레이트 수동 구현 | `unsafe impl Send/Sync` | `UnsafeCell`은 `Sync` 자동 구현 불가. SPSC 안전성을 근거로 프로그래머가 직접 선언. `T: Send`/`T: Sync` 바운드 필요 |
| Arc를 통한 스레드 공유 | `Arc::new()`, `Arc::clone()` | 참조 카운트만 원자적으로 관리. 내부 데이터의 동시 접근은 보장하지 않음 |
| 스레드 생성과 반환 | `thread::spawn(move \|\| -> T { ... })` | `move` 클로저로 소유권 이동. 클로저 반환값은 `handle.join().unwrap()`으로 수신 |

## 7단계: False Sharing 방지

| 개념 | Rust 기능 | 설명 |
|------|----------|------|
| False Sharing | — | 서로 다른 변수가 같은 캐시 라인(64바이트)에 위치할 때, 한 코어의 쓰기가 다른 코어의 캐시 라인을 무효화하는 현상. 매 push/pop마다 발생하여 성능 저하 |
| 캐시 라인 정렬 | `#[repr(align(64))]` | 구조체의 크기와 정렬을 64바이트로 강제. 8바이트 AtomicUsize를 감싸면 나머지 56바이트는 자동 패딩 |
| Newtype 패턴 | `struct CacheAligned(AtomicUsize)` | 튜플 구조체로 기존 타입을 감싸서 새로운 속성(정렬)을 부여. 내부 접근은 `.0`으로 수행 |
| 필드 재배치 | — | Rust 컴파일러는 기본적으로 구조체 필드 순서를 재배치할 수 있음. `#[repr(C)]`로 방지 가능하나, 필드 자체에 정렬을 강제하면 불필요 |
