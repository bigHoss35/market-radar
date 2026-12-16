pipeline {
    agent any

    options {
        skipDefaultCheckout(true)
        disableConcurrentBuilds()
        timestamps()
        timeout(time: 30, unit: 'MINUTES')
        buildDiscarder(logRotator(numToKeepStr: '30'))
    }

    parameters {
        booleanParam(name: 'RUN_DEEP_LOAD', defaultValue: false, description: 'Run the 120,000-event replay load test')
    }

    stages {
        stage('Checkout') {
            steps {
                deleteDir()
                checkout scm
            }
        }

        stage('Python regression') {
            steps {
                sh 'python3 -m unittest discover -s tests -v'
            }
        }

        stage('Semantic validation') {
            steps {
                sh 'scripts/validate-ontology.sh'
            }
        }

        stage('Secret boundary audit') {
            steps {
                sh 'python3 -m unittest tests.test_secret_contracts -v'
            }
        }

        stage('Web type, component and build') {
            steps {
                sh 'cd web && npm ci'
                sh 'cd web && npm run typecheck'
                sh 'cd web && npm test'
                sh 'cd web && npm run build'
            }
        }

        stage('Web browser integration') {
            steps {
                sh 'cd web && npx playwright install chromium'
                sh 'cd web && npm run test:e2e'
            }
        }

        stage('Rust quality') {
            steps {
                sh 'cargo fmt --all -- --check'
                sh 'cargo clippy --locked --workspace --all-targets'
            }
        }

        stage('Rust unit and integration') {
            steps {
                sh 'cargo test --locked --workspace'
            }
        }

        stage('Deterministic audit bundle') {
            steps {
                sh 'cargo run --locked -p market-radar-api --bin market-radar-v2 -- run --repo-root . --archive-root archives/generated/jenkins --audit-root audits/generated/jenkins'
                sh 'cargo run --locked -p market-radar-api --bin market-radar-v2 -- verify --repo-root . --archive-root archives/generated/jenkins --audit-root audits/generated/jenkins'
            }
        }

        stage('Deep load') {
            when {
                expression { return params.RUN_DEEP_LOAD }
            }
            steps {
                sh 'scripts/test-v2-deep.sh'
            }
        }
    }

    post {
        always {
            archiveArtifacts artifacts: 'archives/generated/jenkins/**,audits/generated/jenkins/**,web/dist/**,web/playwright-report/**,web/test-results/**', allowEmptyArchive: true, fingerprint: true
        }
    }
}

