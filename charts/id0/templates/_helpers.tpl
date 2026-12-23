{{- define "id0.name" -}}
{{- default .Chart.Name .Values.nameOverride | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- define "id0.fullname" -}}
{{- if .Values.fullnameOverride -}}
{{- .Values.fullnameOverride | trunc 63 | trimSuffix "-" -}}
{{- else -}}
{{- printf "%s-%s" .Release.Name (include "id0.name" .) | trunc 63 | trimSuffix "-" -}}
{{- end -}}
{{- end -}}

{{- define "id0.labels" -}}
app.kubernetes.io/name: {{ include "id0.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
helm.sh/chart: {{ printf "%s-%s" .Chart.Name .Chart.Version }}
{{- end -}}

{{- define "id0.selectorLabels" -}}
app.kubernetes.io/name: {{ include "id0.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}

{{- define "id0.postgresName" -}}
{{- printf "%s-postgresql" (include "id0.fullname" .) | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{/* The DATABASE_URL id0 connects with (always a NOSUPERUSER role). */}}
{{- define "id0.databaseUrl" -}}
{{- if .Values.postgresql.enabled -}}
{{- $pw := required "postgresql.appPassword is required when postgresql.enabled" .Values.postgresql.appPassword -}}
{{- printf "postgres://%s:%s@%s:5432/%s" .Values.postgresql.appUser $pw (include "id0.postgresName" .) .Values.postgresql.database -}}
{{- else -}}
{{- required "externalDatabase.url is required when postgresql.enabled is false" .Values.externalDatabase.url -}}
{{- end -}}
{{- end -}}
